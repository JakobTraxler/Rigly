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
