using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;
class Launcher {
    [STAThread] static void Main(string[] args) {
        var root = AppDomain.CurrentDomain.BaseDirectory;
        var shell = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
        var script = Path.Combine(root, "Dashboard.ps1");
        try {
            foreach (string name in new[] {"Dashboard.ps1", "Engine.ps1", "View.xaml", "Pilot.ico", "DisplayBridge.dll"}) {
                if (!File.Exists(Path.Combine(root, name))) {
                    MessageBox.Show("Missing " + name + ". Reinstall or extract the complete ZIP.", "StretchPilot");
                    return;
                }
            }
            var start = new ProcessStartInfo(shell, "-NoProfile -STA -WindowStyle Hidden -File \"" + script + "\"");
            if (args.Length == 1 && args[0] == "--login") start.Arguments += " -LoginLaunch";
            start.WorkingDirectory = root;
            start.UseShellExecute = true;
            var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
            if (!new System.Security.Principal.WindowsPrincipal(identity).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator))
                start.Verb = "runas";
            start.WindowStyle = ProcessWindowStyle.Hidden;
            using (var p = Process.Start(start)) {
                if (!p.WaitForExit(5000)) return;
                if (p.ExitCode != 0) MessageBox.Show("Startup failed (code " + p.ExitCode + "). Check downloaded script restrictions and extract all files. Run StretchPilot.cmd as administrator for details.", "StretchPilot");
            }
        } catch (System.ComponentModel.Win32Exception e) {
            if (e.NativeErrorCode != 1223) MessageBox.Show("Windows could not start the dashboard.", "StretchPilot");
        } catch { MessageBox.Show("Check that all files are extracted together.", "StretchPilot"); }
    }
}
