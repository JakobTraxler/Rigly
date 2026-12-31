// Liest die Sensoren über LibreHardwareMonitorLib und schreibt sie einmal pro Sekunde als JSON-Zeile.
// Endet, sobald Rigly die Standardeingabe schließt.
using System;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;
using System.Threading;

static class P
{
    static readonly string Ordner = AppDomain.CurrentDomain.BaseDirectory;

    static int Main()
    {
        Console.OutputEncoding = new UTF8Encoding(false);
        AppDomain.CurrentDomain.AssemblyResolve += (s, e) =>
        {
            string p = Path.Combine(Ordner, new AssemblyName(e.Name).Name + ".dll");
            return File.Exists(p) ? Assembly.LoadFrom(p) : null;
        };
        var t = new Thread(() => { try { while (Console.In.Read() >= 0) { } } catch { } Environment.Exit(0); });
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
        Console.WriteLine(treiber ? "#ok" : "#treiber");
        while (true)
        {
            var b = new StringBuilder("[");
            foreach (var h in c.Hardware) Geraet(h, h, b);
            Lenovo.Luefter(b);
            b.Append(']');
            Console.WriteLine(b.ToString());
            Console.Out.Flush();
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
