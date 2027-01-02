// Liest die Sensoren über LibreHardwareMonitorLib und schreibt sie einmal pro Sekunde als JSON-Zeile.
// Endet, sobald Rigly die Standardeingabe schließt. Regelt auf dem Huawei MateBook 14 (FLMH) außerdem die Lüfter.
// Befehle über die Standardeingabe: „luefter auto“, „luefter voll“, „luefter kurve 0:3200 58:3800 …“
using System;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;
using System.Threading;

static class P
{
    static readonly string Ordner = AppDomain.CurrentDomain.BaseDirectory;

    static int Main(string[] args)
    {
        if (args.Length == 3 && args[0] == "--wache") return Huawei.Wache(int.Parse(args[1]), args[2]);
        if (args.Length == 1 && args[0] == "--pruefen") return Huawei.Pruefen();
        Console.OutputEncoding = new UTF8Encoding(false);
        AppDomain.CurrentDomain.AssemblyResolve += (s, e) =>
        {
            string p = Path.Combine(Ordner, new AssemblyName(e.Name).Name + ".dll");
            return File.Exists(p) ? Assembly.LoadFrom(p) : null;
        };
        var t = new Thread(() =>
        {
            try { string z; while ((z = Console.In.ReadLine()) != null) if (z.StartsWith("luefter ")) Huawei.Befehl(z.Substring(8).Trim()); } catch { }
            Huawei.Ende();
            Environment.Exit(0);
        });
        t.IsBackground = true;
        t.Start();
        try { return Lauf.Los(); }
        catch (Exception e)
        {
            Console.WriteLine("#Fehler im Sensor-Modul: " + e.GetType().Name + ": " + e.Message.Replace("\r", " ").Replace("\n", " "));
            return 1;
        }
    }
}

// Lüfterdrehzahlen von Lenovo Legion und LOQ über deren WMI-Schnittstelle. Es wird nur gelesen.
static class Lenovo
{
    static int fehler = 0, n = 0;
    static System.Management.ManagementObject neu, alt;
    static bool gesucht = false;
    static uint[] merk = null;

    static System.Management.ManagementObject Objekt(string k)
    {
        try { foreach (System.Management.ManagementObject o in new System.Management.ManagementObjectSearcher("root\\WMI", "SELECT * FROM " + k).Get()) return o; } catch { }
        return null;
    }
    static uint Rufe(System.Management.ManagementObject o, string m, string ein, uint w, string aus)
    {
        using (var p = o.GetMethodParameters(m))
        {
            p[ein] = w;
            using (var r = o.InvokeMethod(m, p, null)) return Convert.ToUInt32(r[aus]);
        }
    }
    static uint[] Lesen()
    {
        if (neu != null) { try { return new uint[] { Rufe(neu, "GetFeatureValue", "IDs", 0x04030001, "Value"), Rufe(neu, "GetFeatureValue", "IDs", 0x04030002, "Value") }; } catch { neu = null; } }
        if (alt != null) return new uint[] { Rufe(alt, "Fan_GetCurrentFanSpeed", "FanID", 0, "CurrentFanSpeed"), Rufe(alt, "Fan_GetCurrentFanSpeed", "FanID", 1, "CurrentFanSpeed") };
        return null;
    }
    public static void Luefter(StringBuilder b)
    {
        if (fehler > 2) return;
        try
        {
            if (!gesucht)
            {
                gesucht = true;
                string h = Convert.ToString(Microsoft.Win32.Registry.GetValue("HKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemManufacturer", ""));
                if (!h.StartsWith("LENOVO", StringComparison.OrdinalIgnoreCase)) { fehler = 9; return; }
                neu = Objekt("LENOVO_OTHER_METHOD");
                alt = Objekt("LENOVO_FAN_METHOD");
                if (neu == null && alt == null) { fehler = 9; return; }
            }
            if (n++ % 2 == 0) merk = Lesen();
            if (merk == null) { fehler = 9; return; }
            // Unsinnige Werte heißen: dieses Modell antwortet anders
            if (merk[0] > 15000 || merk[1] > 15000) { fehler = 9; return; }
            for (int i = 0; i < 2; i++)
            {
                if (b.Length > 1) b.Append(',');
                b.Append("{\"g\":\"Lenovo\",\"a\":\"Lenovo\",\"n\":\"").Append(i).Append("\",\"t\":\"Fan\",\"w\":").Append(merk[i]).Append('}');
            }
        }
        catch { fehler++; }
    }
}

// Lüfter des Huawei MateBook 14 (2024, FLMH) über die Firmware-Schnittstelle des Herstellers.
// 02 11 <Lüfter> 01 <U/min> stellt eine Drehzahl ein, 02 11 00 00 gibt die Regelung zurück. 02 02 05 liest die Temperatur, 02 08 <Lüfter> die Drehzahl.
// Solange Rigly regelt, passt die Huawei-Automatik nicht auf. Deshalb: zurück bei Hitze, Lesefehlern und stehenden Lüftern,
// und ein zweiter Prozess gibt die Lüfter frei, wenn dieser hier abstürzt oder hängt.
static class Huawei
{
    public const int Heiss = 85, Kuehl = 72, Mindest = 1200;
    public static readonly int[] Erlaubt = { 3200, 3800, 5100, 6300, 7400, 9300, 12000 };
    // gegen diese Funktion läuft auch die Selbstprüfung mit nachgestellter Firmware
    public static Func<byte[], byte[]> Firmware = Echt;
    static readonly object S = new object();
    static System.Management.ManagementObject o;
    static int modell = -1;
    static string merk;
    // gewünscht: 0 Automatik, 1 volle Drehzahl, 2 Kurve
    static int soll = 0;
    static int[][] kurve = new int[0][];
    static bool hand = false, pause = false;
    static int punkt = -1, runter = 0, steht = 0, fehler = 0, runde = 0;
    public static int Temp = -1;
    public static int[] Upm = { -1, -1 };
    static string letzte = "";

    static byte[] Echt(byte[] b)
    {
        if (o == null)
        {
            foreach (System.Management.ManagementObject x in new System.Management.ManagementObjectSearcher("root\\WMI", "SELECT * FROM OemWMIMethod").Get())
                if (o == null || Convert.ToString(x["InstanceName"]).EndsWith("HWMI_0", StringComparison.OrdinalIgnoreCase)) o = x;
            if (o == null) throw new Exception("keine Huawei-Steuerung");
        }
        var e = new byte[64];
        Array.Copy(b, e, b.Length);
        using (var p = o.GetMethodParameters("OemWMIfun"))
        {
            p["u8Input"] = e;
            using (var r = o.InvokeMethod("OemWMIfun", p, null)) return (byte[])r["u8Output"];
        }
    }
    static byte[] Ruf(params byte[] b)
    {
        // Manche Aufrufe beantwortet die Firmware erst beim zweiten Mal
        for (int i = 0; i < 3; i++) { var a = Firmware(b); if (a != null && a.Length > 2 && a[0] == 0) return a; Thread.Sleep(30); }
        throw new Exception("Die Firmware antwortet nicht.");
    }
    static void Drehzahl(int u) { for (byte i = 0; i < 2; i++) { hand = true; Ruf(2, 0x11, i, 1, (byte)(u & 255), (byte)(u >> 8)); } }
    public static bool Frei()
    {
        for (int i = 0; i < 5; i++) { try { Ruf(2, 0x11, 0, 0, 0, 0); hand = false; punkt = -1; return true; } catch { Thread.Sleep(400); } }
        return false;
    }
    public static bool Passt()
    {
        if (modell < 0)
        {
            const string k = "HKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\BIOS";
            string h = Convert.ToString(Microsoft.Win32.Registry.GetValue(k, "SystemManufacturer", "")), m = Convert.ToString(Microsoft.Win32.Registry.GetValue(k, "SystemProductName", ""));
            modell = h.StartsWith("HUAWEI", StringComparison.OrdinalIgnoreCase) && m.StartsWith("FLMH", StringComparison.OrdinalIgnoreCase) ? 1 : 0;
        }
        return modell == 1;
    }
    static void Sag(string t) { if (t != letzte) { letzte = t; lock (Console.Out) { Console.WriteLine("!" + t); Console.Out.Flush(); } } }
    public static void Befehl(string b)
    {
        lock (S)
        {
            if (!Passt()) { Sag("fehler Dieses Modell lässt sich nicht regeln."); return; }
            if (b == "voll") soll = 1;
            else if (b.StartsWith("kurve "))
            {
                var v = Lesen(b.Substring(6));
                if (v == null) { Sag("fehler Die Kurve ist ungültig."); soll = 0; } else { kurve = v; soll = 2; punkt = -1; }
            }
            else soll = 0;
            pause = false; steht = 0; fehler = 0; letzte = "";
        }
    }
    /// Kurve prüfen: beginnt bei 0 Grad, steigt nur an, nur freigegebene Drehzahlen
    public static int[][] Lesen(string s)
    {
        try
        {
            var t = s.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            var v = new int[t.Length][];
            for (int i = 0; i < t.Length; i++)
            {
                var z = t[i].Split(':');
                v[i] = new[] { int.Parse(z[0], CultureInfo.InvariantCulture), int.Parse(z[1], CultureInfo.InvariantCulture) };
                if (Array.IndexOf(Erlaubt, v[i][1]) < 0) return null;
                if (i == 0 ? v[i][0] != 0 : v[i][0] <= v[i - 1][0] || v[i][1] < v[i - 1][1]) return null;
            }
            return v.Length < 2 ? null : v;
        }
        catch { return null; }
    }
    static void Messen()
    {
        var t = Ruf(2, 2, 5);
        Temp = t[1] == 1 ? -t[2] : t[2];
        for (byte i = 0; i < 2; i++) { var r = Ruf(2, 8, i); Upm[i] = r[1] | r[2] << 8; }
    }
    static void Halt(string warum) { soll = 0; if (!Frei()) warum += " Die Automatik ließ sich nicht wieder einschalten, bitte den Laptop neu starten."; Sag("fehler " + warum); }
    /// Ein Schritt der Regelung, alle zwei Sekunden
    public static void Schritt()
    {
        lock (S)
        {
            runde++;
            try { Messen(); fehler = 0; }
            catch (Exception e) { if (hand && ++fehler >= 2) Halt("Temperatur oder Drehzahl waren nicht mehr lesbar, deshalb regelt wieder Huawei. " + e.Message); return; }
            try
            {
                if (soll == 0) { if (hand && !Frei()) { Sag("fehler Die Automatik ließ sich nicht wieder einschalten."); return; } Weg(); Sag("auto"); return; }
                // Eine hingestellte Kurve endet bei Hitze. Volle Drehzahl kühlt dagegen am besten und bleibt an.
                if (soll == 2 && !pause && Temp >= Heiss) { pause = true; Frei(); Puls(); Sag("heiss"); return; }
                if (pause) { if (Temp > Kuehl) { Puls(); return; } pause = false; punkt = -1; }
                int ziel;
                if (soll == 1) { ziel = 12000; if (punkt != 99 || runde % 5 == 0) Drehzahl(ziel); punkt = 99; }
                else
                {
                    int w = 0;
                    for (int i = 0; i < kurve.Length; i++) if (Temp >= kurve[i][0]) w = i;
                    bool neu = false;
                    if (punkt < 0 || punkt >= kurve.Length || w > punkt) { punkt = w; runter = 0; neu = true; }
                    else if (w < punkt && Temp <= kurve[punkt][0] - 3) { if (++runter >= 3) { punkt = w; runter = 0; neu = true; } }
                    else runter = 0;
                    ziel = kurve[punkt][1];
                    if (neu || runde % 5 == 0) Drehzahl(ziel);
                }
                steht = Upm[0] < Mindest || Upm[1] < Mindest ? steht + 1 : 0;
                // nach dem Einschalten etwas Zeit zum Anlaufen lassen
                if (steht >= 5) { Halt("Ein Lüfter dreht zu langsam, deshalb regelt wieder Huawei."); return; }
                Puls();
                Sag(soll == 1 ? "voll" : "kurve");
            }
            catch (Exception e) { Halt("Die Firmware hat den Befehl nicht angenommen. " + e.Message); }
        }
    }
    // ---- Wächter
    static bool ohneWache = false;
    static void Weg() { if (merk != null) { try { File.Delete(merk); } catch { } merk = null; } }
    static void Puls()
    {
        if (ohneWache) { if (merk == null) merk = Path.GetTempFileName(); return; }
        if (merk == null)
        {
            merk = Path.Combine(Path.GetTempPath(), "RiglyLuefter" + System.Diagnostics.Process.GetCurrentProcess().Id + ".txt");
            File.WriteAllText(merk, "an");
            var i = new System.Diagnostics.ProcessStartInfo(Assembly.GetExecutingAssembly().Location, "--wache " + System.Diagnostics.Process.GetCurrentProcess().Id + " \"" + merk + "\"") { UseShellExecute = false, CreateNoWindow = true };
            System.Diagnostics.Process.Start(i);
        }
        else File.WriteAllText(merk, "an");
    }
    public static int Wache(int pid, string datei)
    {
        while (true)
        {
            Thread.Sleep(2000);
            if (!File.Exists(datei)) return 0;
            bool lebt = false;
            try { lebt = !System.Diagnostics.Process.GetProcessById(pid).HasExited; } catch { }
            if (lebt && (DateTime.UtcNow - File.GetLastWriteTimeUtc(datei)).TotalSeconds < 20) continue;
            bool ok = Frei();
            // hängt der Regler nur und fängt sich wieder, schreibt er die Datei neu, dann geht die Wache weiter
            if (lebt && ok) { Thread.Sleep(10000); continue; }
            try { File.Delete(datei); } catch { }
            return ok ? 0 : 1;
        }
    }
    public static void Ende()
    {
        bool da = Monitor.TryEnter(S, 3000);
        try { soll = 0; bool ok = !hand || Frei(); if (ok) Weg(); } catch { } finally { if (da) Monitor.Exit(S); }
    }
    public static void Starten()
    {
        if (!Passt()) return;
        var t = new Thread(() => { while (true) { Schritt(); Thread.Sleep(2000); } });
        t.IsBackground = true;
        t.Start();
    }
    public static void Werte(StringBuilder b)
    {
        if (Temp < 1) return;
        for (int i = 0; i < 3; i++)
        {
            if (b.Length > 1) b.Append(',');
            b.Append("{\"g\":\"Huawei\",\"a\":\"Huawei\",\"n\":\"").Append(i).Append("\",\"t\":\"").Append(i < 2 ? "Fan" : "Temperature").Append("\",\"w\":").Append(i < 2 ? Math.Max(0, Upm[i]) : Temp).Append('}');
        }
    }
    /// Selbstprüfung der Regelung gegen eine nachgestellte Firmware. 0 = alles richtig
    public static int Pruefen()
    {
        int temp = 50, aufruf = 0; var u = new[] { 3900, 3900 }; bool h = false, taub = false, klemmt = false;
        Firmware = b =>
        {
            aufruf++;
            var a = new byte[256];
            if (taub) { a[0] = 1; return a; }
            if (aufruf % 7 == 3) { a[0] = 1; return a; }
            if (b[1] == 2) a[2] = (byte)temp;
            else if (b[1] == 8) { int x = klemmt ? 300 : u[b[2]]; a[1] = (byte)(x & 255); a[2] = (byte)(x >> 8); }
            else if (b[1] == 0x11) { if (b[3] == 0) { h = false; u[0] = u[1] = 3900; } else { h = true; u[b[2]] = Math.Min(7100, b[4] | b[5] << 8); } }
            return a;
        };
        modell = 1;
        ohneWache = true;
        Action<bool, string> muss = (ok, t) => { if (!ok) { Console.WriteLine("FALSCH: " + t + " (Temp " + temp + ", " + u[0] + ", hand " + h + ")"); Environment.Exit(1); } };
        Action<int> n = k => { for (int i = 0; i < k; i++) Schritt(); };
        muss(Lesen("0:3200 58:3800") != null && Lesen("0:3200 58:3100") == null && Lesen("10:3200 58:3800") == null && Lesen("0:5100 58:3800") == null && Lesen("0:3200 0:3800") == null && Lesen("x") == null, "Kurve prüfen");
        n(3); muss(!h, "ohne Befehl bleibt die Automatik an");
        Befehl("kurve 0:3200 58:3800 64:5100 70:6300"); n(2); muss(h && u[0] == 3200 && u[1] == 3200, "kühl");
        temp = 65; n(1); muss(u[0] == 5100, "wärmer");
        temp = 62; n(6); muss(u[0] == 5100, "drei Grad Abstand halten");
        temp = 60; n(4); muss(u[0] == 3800, "nach drei Messungen leiser");
        temp = 86; n(1); muss(!h, "Hitze gibt an Huawei zurück");
        temp = 80; n(3); muss(!h, "bleibt dort, bis es kühl ist");
        temp = 70; n(1); muss(h && u[0] == 6300, "danach wieder die Kurve");
        Befehl("voll"); temp = 90; n(3); muss(h && u[0] == 7100, "volle Drehzahl bleibt auch bei Hitze");
        Befehl("auto"); n(1); muss(!h, "Automatik");
        temp = 50; Befehl("voll"); n(1); klemmt = true; n(6); muss(!h, "stehender Lüfter"); klemmt = false; n(3); muss(!h, "und bleibt aus");
        Befehl("voll"); n(1); muss(h, "neu eingeschaltet"); taub = true; n(3); taub = false; n(1); muss(!h, "nach Lesefehlern zurück an Huawei");
        Befehl("voll"); n(1); Ende(); muss(!h && merk == null, "Beenden räumt auf");
        Console.WriteLine("Regelung in Ordnung");
        return 0;
    }
}

static class Lauf
{
    static string J(string s)
    {
        var b = new StringBuilder("\"");
        foreach (char c in s ?? "")
            if (c == '"' || c == '\\') b.Append('\\').Append(c);
            else if (c < ' ') b.Append(' ');
            else b.Append(c);
        return b.Append('"').ToString();
    }

    public static int Los()
    {
        // Grafikkarte und Laufwerke liest Rigly selbst: so bleibt die NVIDIA-Karte im Akkubetrieb schlafen.
        var c = new LibreHardwareMonitor.Hardware.Computer { IsCpuEnabled = true, IsMemoryEnabled = true, IsMotherboardEnabled = true };
        c.Open();
        bool treiber = false;
        try { treiber = LibreHardwareMonitor.PawnIo.PawnIo.IsInstalled; } catch { }
        lock (Console.Out) Console.WriteLine(treiber ? "#ok" : "#treiber");
        Huawei.Starten();
        while (true)
        {
            var b = new StringBuilder("[");
            foreach (var h in c.Hardware) Geraet(h, h, b);
            Lenovo.Luefter(b);
            Huawei.Werte(b);
            b.Append(']');
            lock (Console.Out) { Console.WriteLine(b.ToString()); Console.Out.Flush(); }
            Thread.Sleep(1000);
        }
    }

    static void Geraet(LibreHardwareMonitor.Hardware.IHardware h, LibreHardwareMonitor.Hardware.IHardware oben, StringBuilder b)
    {
        try { h.Update(); } catch { return; }
        foreach (var s in h.Sensors)
        {
            if (!s.Value.HasValue || float.IsNaN(s.Value.Value) || float.IsInfinity(s.Value.Value)) continue;
            if (b.Length > 1) b.Append(',');
            b.Append("{\"g\":").Append(J(h.Name)).Append(",\"a\":").Append(J(h.HardwareType.ToString()))
             .Append(",\"n\":").Append(J(s.Name)).Append(",\"t\":").Append(J(s.SensorType.ToString()))
             .Append(",\"w\":").Append(s.Value.Value.ToString("0.###", CultureInfo.InvariantCulture)).Append('}');
        }
        foreach (var u in h.SubHardware) Geraet(u, oben, b);
    }
}
