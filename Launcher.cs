using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;
class Launcher {
    static string CheckFiles(string root) {
        foreach (string name in new[] {"Dashboard.ps1","Engine.ps1","View.xaml","Pilot.ico","DisplayBridge.dll"}) {
            var path = Path.Combine(root,name);
            try {
                using (var expected = typeof(Launcher).Assembly.GetManifestResourceStream(name))
                using (var actual = File.OpenRead(path))
                using (var hash = System.Security.Cryptography.SHA256.Create()) {
                    if (expected == null || expected.Length != actual.Length ||
                        !Convert.ToBase64String(hash.ComputeHash(expected)).Equals(Convert.ToBase64String(hash.ComputeHash(actual))))
                        return name;
                }
            } catch { return name; }
        }
        return null;
    }
    [STAThread] static void Main(string[] args) {
        bool verify = args.Length == 1 && args[0] == "--verify";
        if (verify) Environment.ExitCode = 2;
        var root = AppDomain.CurrentDomain.BaseDirectory;
        var shell = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
        var script = Path.Combine(root, "Dashboard.ps1");
        try {
            string issue = CheckFiles(root);
            if (verify) {
                Environment.ExitCode = issue == null ? 0 : 2;
                return;
            }
            if (issue != null) {
                MessageBox.Show("Cannot verify " + issue + ". Close StretchPilot and reinstall the complete release. Your display has not been changed.", "StretchPilot | Check installation");
                return;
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
                if (p.ExitCode != 0) MessageBox.Show("Startup failed (code " + p.ExitCode + "). Install the complete release with StretchPilot-Setup.exe. If scripts are blocked by your organization, contact your administrator.", "StretchPilot");
            }
        } catch (System.ComponentModel.Win32Exception e) {
            if (e.NativeErrorCode != 1223) MessageBox.Show("Windows could not start the dashboard.", "StretchPilot");
        } catch { MessageBox.Show("Check that all files are extracted together.", "StretchPilot"); }
    }
}
