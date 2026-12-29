using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;
class Launcher {
    [STAThread] static void Main() {
        var root = AppDomain.CurrentDomain.BaseDirectory;
        var shell = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
        var script = Path.Combine(root, "Dashboard.ps1");
        try {
            if (!File.Exists(script)) throw new FileNotFoundException();
            var start = new ProcessStartInfo(shell, "-NoProfile -STA -WindowStyle Hidden -File \"" + script + "\"");
            start.WorkingDirectory = root;
            start.UseShellExecute = true;
            start.Verb = "runas";
            start.WindowStyle = ProcessWindowStyle.Hidden;
            using (var p = Process.Start(start)) {
                p.WaitForExit();
                if (p.ExitCode != 0) MessageBox.Show("Dashboard exited with an error. Run StretchPilot.cmd as administrator for details.", "StretchPilot");
            }
        } catch (System.ComponentModel.Win32Exception e) {
            if (e.NativeErrorCode != 1223) MessageBox.Show("Windows could not start the dashboard.", "StretchPilot");
        } catch { MessageBox.Show("Check that all files are extracted together.", "StretchPilot"); }
    }
}
