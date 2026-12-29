using System;
using System.Runtime.InteropServices;
public class StretchV51FocusDisplay {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Ansi)]
  public struct DEVMODE {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmDeviceName;
    public short dmSpecVersion; public short dmDriverVersion; public short dmSize; public short dmDriverExtra;
    public int dmFields;
    public int dmPositionX; public int dmPositionY; public int dmDisplayOrientation; public int dmDisplayFixedOutput;
    public short dmColor; public short dmDuplex; public short dmYResolution; public short dmTTOption; public short dmCollate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmFormName;
    public short dmLogPixels;
    public int dmBitsPerPel; public int dmPelsWidth; public int dmPelsHeight;
    public int dmDisplayFlags; public int dmDisplayFrequency;
    public int dmICMMethod; public int dmICMIntent; public int dmMediaType; public int dmDitherType;
    public int dmReserved1; public int dmReserved2; public int dmPanningWidth; public int dmPanningHeight;
  }
  [DllImport("user32.dll", CharSet=CharSet.Ansi)]
  public static extern bool EnumDisplaySettings(string dev, int mode, ref DEVMODE dm);
  [DllImport("user32.dll", CharSet=CharSet.Ansi)]
  public static extern int ChangeDisplaySettingsEx(string dev, ref DEVMODE dm, IntPtr hwnd, int flags, IntPtr lp);
  [StructLayout(LayoutKind.Sequential)] public struct LUID { public uint Low; public int High; }
  [StructLayout(LayoutKind.Sequential)] public struct Source { public LUID adapter; public uint id, mode, status; }
  [StructLayout(LayoutKind.Sequential)] public struct Target {
    public LUID adapter; public uint id, mode, technology, rotation, scaling, numerator, denominator, scanline;
    public int available; public uint status;
  }
  [StructLayout(LayoutKind.Sequential)] public struct PathInfo { public Source source; public Target target; public uint flags; }
  [StructLayout(LayoutKind.Sequential)] public struct Header { public uint type, size; public LUID adapter; public uint id; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct TargetName {
    public Header header; public uint flags, technology; public ushort manufacturer, product; public uint connector;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string friendly;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string devicePath;
  }
  [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint pathCount, out uint modeCount);
  [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint pathCount, [Out] PathInfo[] paths, ref uint modeCount, IntPtr modes, IntPtr topology);
  [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref TargetName name);
  public static bool RunningGame(string name, int session) {
    bool found=false;
    foreach(System.Diagnostics.Process game in System.Diagnostics.Process.GetProcessesByName(name)) {
      try { if(game.SessionId==session) found=true; }
      catch(InvalidOperationException) {}
      catch(System.ComponentModel.Win32Exception) {}
      finally { game.Dispose(); }
    }
    return found;
  }
  public static string ActivePanel(string expected) { return VerifyDisplay(expected,true); }
  public static string ActiveMonitorId() {
    string path=ReadRoute(null,false,true);
    if(String.IsNullOrEmpty(path) || !path.StartsWith(@"\\?\DISPLAY#",StringComparison.OrdinalIgnoreCase))
        throw new Exception("No display interface.");
    int suffix=path.LastIndexOf("#{",StringComparison.Ordinal);
    if(suffix<=4) throw new Exception("Unknown display interface.");
    string id=path.Substring(4,suffix-4).Replace('#','\\');
    if(Problem(id)!=0) throw new Exception("Use device enumeration.");
    VerifyDisplay(id,false);
    return id;
  }
  public static string VerifyDisplay(string expected, bool requireInternal) {
    return ReadRoute(expected,requireInternal,false);
  }
  static string ReadRoute(string expected, bool requireInternal, bool readPath) {
    for (int attempt=0; attempt<3; attempt++) {
      uint count, modes;
      int r=GetDisplayConfigBufferSizes(2, out count, out modes);
      if(r!=0) throw new Exception("GetDisplayConfigBufferSizes: "+r);
      if(count==0 || count>64 || modes>256) throw new Exception("Unexpected display configuration counts.");
      PathInfo[] paths=new PathInfo[count];
      IntPtr buffer=Marshal.AllocHGlobal(Math.Max(1,(int)modes)*64);
      try {
        r=QueryDisplayConfig(2,ref count,paths,ref modes,buffer,IntPtr.Zero);
        if(r==122) continue;
        if(r!=0) throw new Exception("QueryDisplayConfig: "+r);
        if(count!=1) throw new Exception("Expected exactly one active display path; found "+count);
        // When the panel devnode is disabled, its reported monitor name can change.
        // Keep checking the actual single active display route without demanding the old EDID.
        string route=paths[0].source.adapter.High.ToString("X8")+":"+paths[0].source.adapter.Low.ToString("X8");
        if(!readPath && String.IsNullOrEmpty(expected)) return route;
        TargetName name=new TargetName();
        name.header.type=2; name.header.size=(uint)Marshal.SizeOf(typeof(TargetName));
        name.header.adapter=paths[0].target.adapter; name.header.id=paths[0].target.id;
        r=DisplayConfigGetDeviceInfo(ref name);
        if(r!=0) throw new Exception("DisplayConfigGetDeviceInfo: "+r);
        if(readPath) return name.devicePath;
        string prefix=@"\\?\"+expected.Replace('\\','#')+"#";
        if(String.IsNullOrEmpty(name.devicePath) || !name.devicePath.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))
          throw new Exception("Active display is not the verified panel");
        uint t=paths[0].target.technology;
        if(requireInternal && t!=0x80000000u && t!=11 && t!=6) throw new Exception("Active panel is not reported as internal/embedded: "+t);
        return route;
      } finally { Marshal.FreeHGlobal(buffer); }
    }
    throw new Exception("Display configuration changed during validation.");
  }
  [StructLayout(LayoutKind.Sequential)] public struct MSG {
    public IntPtr hwnd; public uint message; public UIntPtr wParam; public IntPtr lParam; public uint time; public int x,y; public uint lPrivate;
  }
  [DllImport("user32.dll",SetLastError=true)] static extern bool RegisterHotKey(IntPtr hwnd,int id,uint modifiers,uint vk);
  [DllImport("user32.dll",SetLastError=true)] static extern bool UnregisterHotKey(IntPtr hwnd,int id);
  [DllImport("user32.dll")] static extern bool PeekMessage(out MSG msg,IntPtr hwnd,uint min,uint max,uint remove);
  public static bool ArmHotkey() { return RegisterHotKey(IntPtr.Zero, 41, 0x4003, 0x79); }
  public static void ReleaseHotkey() { UnregisterHotKey(IntPtr.Zero,41); }
  public static bool StopKey() { MSG m; bool stop=false; while(PeekMessage(out m,IntPtr.Zero,0x0312,0x0312,1)) if(m.wParam.ToUInt64()==41) stop=true; return stop; }
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  // 1 = game owns foreground; 0 = another process; -1 = unknown/transition.
  public static int GameForeground(int session) {
    IntPtr hwnd=GetForegroundWindow();
    if(hwnd==IntPtr.Zero) return -1;
    uint pid;
    if(GetWindowThreadProcessId(hwnd,out pid)==0 || pid==0) return -1;
    try {
      using(var proc=System.Diagnostics.Process.GetProcessById((int)pid)) {
        if(proc.SessionId!=session || proc.HasExited) return -1;
        string name=proc.ProcessName;
        if(GetForegroundWindow()!=hwnd) return -1;
        return (String.Equals(name,"VALORANT",StringComparison.OrdinalIgnoreCase) ||
                String.Equals(name,"VALORANT-Win64-Shipping",StringComparison.OrdinalIgnoreCase)) ? 1 : 0;
      }
    } catch(ArgumentException) { return -1; }
      catch(InvalidOperationException) { return -1; }
      catch(System.ComponentModel.Win32Exception) { return -1; }
  }
  public static string GameProcess(int session) {
    foreach(string n in new string[]{"VALORANT","VALORANT-Win64-Shipping"}) {
      var list=System.Diagnostics.Process.GetProcessesByName(n);
      try { foreach(var proc in list) { try { if(proc.SessionId==session) return n+" PID="+proc.Id; } catch(InvalidOperationException) {} catch(System.ComponentModel.Win32Exception) {} } }
      finally { foreach(var proc in list) proc.Dispose(); }
    }
    return null;
  }
  // Configuration Manager: avoid repeated PnP CIM provider round trips.
  [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
  static extern uint CM_Locate_DevNodeW(out uint node, string id, uint flags);
  [DllImport("cfgmgr32.dll")] static extern uint CM_Get_DevNode_Status(out uint status, out uint problem, uint node, uint flags);
  [DllImport("cfgmgr32.dll")] static extern uint CM_Disable_DevNode(uint node, uint flags);
  [DllImport("cfgmgr32.dll")] static extern uint CM_Enable_DevNode(uint node, uint flags);
  static uint Locate(string id) {
    if(String.IsNullOrEmpty(id)) throw new Exception("Missing device ID.");
    uint node; uint r=CM_Locate_DevNodeW(out node,id,0);
    if(r!=0) throw new Exception("CM_Locate_DevNode: "+r);
    return node;
  }
  public static int Problem(string id) {
    uint status, problem; uint r=CM_Get_DevNode_Status(out status,out problem,Locate(id),0);
    if(r!=0) throw new Exception("CM_Get_DevNode_Status: "+r);
    return (status & 0x400u) != 0 ? (int)problem : 0; // DN_HAS_PROBLEM
  }
  public static void DisablePanel(string id) {
    if(Problem(id)!=0) throw new Exception("Panel is not healthy before disable.");
    // No CM_DISABLE_PERSIST: Windows should enable the device again on reboot.
    uint r=CM_Disable_DevNode(Locate(id),1);
    if(r!=0) throw new Exception("CM_Disable_DevNode: "+r);
  }
  public static void EnablePanel(string id) {
    if(Problem(id)!=22) throw new Exception("Panel is not in disabled-device state.");
    uint r=CM_Enable_DevNode(Locate(id),0);
    if(r!=0) throw new Exception("CM_Enable_DevNode: "+r);
  }
  public static bool RiotRunning(int session) {
    foreach(string n in new string[]{"RiotClientServices","RiotClientUx","RiotClientUxRender"}) {
      var list=System.Diagnostics.Process.GetProcessesByName(n);
      try { foreach(var proc in list) { try { if(proc.SessionId==session && !proc.HasExited) return true; } catch(InvalidOperationException) {} catch(System.ComponentModel.Win32Exception) {} } }
      finally { foreach(var proc in list) proc.Dispose(); }
    }
    return false;
  }
  public static System.Collections.Generic.IEnumerable<string> Modes() {
    int[] d=Current();
    for(int i=0;i<4096;i++){
      DEVMODE m=new DEVMODE();
      m.dmSize=(short)Marshal.SizeOf(typeof(DEVMODE));
      if(!EnumDisplaySettings(null,i,ref m)) yield break;
      if(m.dmDisplayFrequency==d[2] && m.dmBitsPerPel==d[3] && m.dmPelsWidth<=d[0] && m.dmPelsHeight<=d[1])
        yield return m.dmPelsWidth+"x"+m.dmPelsHeight;
    }
  }
  public static int[] Rates(int w, int h) {
    int depth=Current()[3];
    var rates=new System.Collections.Generic.SortedSet<int>();
    for(int i=0;i<4096;i++){
      DEVMODE m=new DEVMODE();
      m.dmSize=(short)Marshal.SizeOf(typeof(DEVMODE));
      if(!EnumDisplaySettings(null,i,ref m)) break;
      if(m.dmPelsWidth==w && m.dmPelsHeight==h && m.dmBitsPerPel==depth && m.dmDisplayFrequency>1)
        rates.Add(m.dmDisplayFrequency);
    }
    return new System.Collections.Generic.List<int>(rates).ToArray();
  }
  public static int[] Current() {
    DEVMODE dm = new DEVMODE();
    dm.dmSize = (short)Marshal.SizeOf(typeof(DEVMODE));
    if (!EnumDisplaySettings(null, -1, ref dm)) throw new Exception("Cannot read primary display mode");
    return new int[] {dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, dm.dmBitsPerPel};
  }
  public static int Change(int w, int h, int hz, int bpp, bool test) {
    for (int i = 0; i < 4096; i++) {
      DEVMODE dm = new DEVMODE();
      dm.dmSize = (short)Marshal.SizeOf(typeof(DEVMODE));
      if (!EnumDisplaySettings(null, i, ref dm)) break;
      if (dm.dmPelsWidth != w || dm.dmPelsHeight != h || dm.dmDisplayFrequency != hz || dm.dmBitsPerPel != bpp) continue;
      dm.dmFields = 0x80000 | 0x100000 | 0x400000 | 0x40000;
      int check = ChangeDisplaySettingsEx(null, ref dm, IntPtr.Zero, 2, IntPtr.Zero);
      if (check != 0) continue;
      return test ? 0 : ChangeDisplaySettingsEx(null, ref dm, IntPtr.Zero, 0, IntPtr.Zero);
    }
    return -2;
  }
}
public static class PilotCaption {
    [DllImport("shell32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    public static extern int SetCurrentProcessExplicitAppUserModelID(string appID);
    [DllImport("dwmapi.dll")]
    public static extern int DwmSetWindowAttribute(IntPtr handle, int id, ref int value, int size);
}

public sealed class PilotResolution {
    public string Mode { get; private set; }
    public string Ratio { get; private set; }
    private int width, height;
    public override string ToString() { return Mode; }

    public static PilotResolution[] Ordered(string[] modes) {
        var result = new System.Collections.Generic.List<PilotResolution>();
        var seen = new System.Collections.Generic.HashSet<string>();
        foreach (string value in modes) {
            if (String.IsNullOrEmpty(value) || !seen.Add(value)) continue;
            string[] pair = value.Split('x');
            int w, h;
            if (pair.Length != 2 || !Int32.TryParse(pair[0], out w) ||
                !Int32.TryParse(pair[1], out h) || w <= 0 || h <= 0) continue;
            int a = w, b = h;
            while (b != 0) { int r = a % b; a = b; b = r; }
            string label = (w / a) + ":" + (h / a);
            if (label == "8:5") label = "16:10";
            if (label == "29:20") label = "1.45:1";
            result.Add(new PilotResolution { Mode=value, Ratio=label, width=w, height=h });
        }
        result.Sort(delegate(PilotResolution x, PilotResolution y) {
            long left = (long)x.width * y.height, right = (long)y.width * x.height;
            return left == right ? y.width.CompareTo(x.width) : left.CompareTo(right);
        });
        return result.ToArray();
    }
}

// The callback only signals. Display changes, game validation and recovery stay on the engine thread.
public sealed class PilotLaunchGate : IDisposable {
    readonly System.Management.ManagementEventWatcher watcher;
    readonly System.Threading.AutoResetEvent wake = new System.Threading.AutoResetEvent(false);
    readonly object sync = new object();
    readonly int session;
    readonly string game;
    bool closed;
    volatile bool failed;
    long latestStart;

    readonly bool multiple;
    public PilotLaunchGate(int sessionId, string processName) : this(sessionId,processName,new string[0]) {}
    public PilotLaunchGate(int sessionId, string processName, string[] extras) {
        session = sessionId;
        game = processName;
        if (!String.IsNullOrEmpty(game) && !System.Text.RegularExpressions.Regex.IsMatch(game, @"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,79}\z"))
            throw new ArgumentException("Invalid game name.");
        string names = String.IsNullOrEmpty(game)
            ? "(ProcessName='VALORANT.exe' OR ProcessName='VALORANT-Win64-Shipping.exe')"
            : "ProcessName='" + game + ".exe'";
        multiple = extras.Length != 0;
        if (extras.Length > 12) throw new ArgumentException("Too many games.");
        foreach (var extra in extras) {
            if (!System.Text.RegularExpressions.Regex.IsMatch(extra, @"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,79}\z"))
                throw new ArgumentException("Invalid game name.");
            names += " OR ProcessName='" + extra + ".exe'";
        }
        if (multiple) names = "(" + names + ")";
        watcher = new System.Management.ManagementEventWatcher(
            "SELECT * FROM Win32_ProcessStartTrace WHERE SessionID=" + session + " AND " + names);
        watcher.EventArrived += OnStart;
        watcher.Stopped += OnStop;
        try { watcher.Start(); } catch { Dispose(); throw; }
    }
    void OnStart(object sender, System.Management.EventArrivedEventArgs args) {
        long timestamp;
        try { timestamp=Convert.ToInt64(args.NewEvent["TIME_CREATED"]); }
        catch(Exception) { timestamp=DateTime.UtcNow.ToFileTimeUtc(); }
        lock(sync) {
            if(closed) return;
            latestStart=timestamp;
            wake.Set();
        }
    }
    void OnStop(object sender, System.Management.StoppedEventArgs args) {
        lock(sync) { if(!closed) { failed=true; wake.Set(); } }
    }
    // 0 = stop, 1 = live candidate, 2 = use previous detector.
    public int Wait(System.Threading.WaitHandle stop) {
        var signals = new System.Threading.WaitHandle[] {stop, wake};
        for(;;) {
            int index=System.Threading.WaitHandle.WaitAny(signals, 800);
            if(index==0 || StretchV51FocusDisplay.StopKey()) return 0;
            if(failed) return 2;
            if(index!=1) continue;
            lock(sync) {
                if(DateTime.UtcNow.ToFileTimeUtc()-latestStart > TimeSpan.FromSeconds(15).Ticks) continue;
            }
            if (multiple) return 1; // Engine checks all live candidates in this session.
            bool live=String.IsNullOrEmpty(game)
                ? StretchV51FocusDisplay.GameProcess(session)!=null
                : StretchV51FocusDisplay.RunningGame(game,session);
            if(live) return 1;
        }
    }
    public void Dispose() {
        lock(sync) { if(closed) return; closed=true; }
        watcher.EventArrived -= OnStart;
        watcher.Stopped -= OnStop;
        try { watcher.Stop(); } catch(System.Management.ManagementException) {}
        finally { watcher.Dispose(); wake.Dispose(); }
    }
}

namespace StretchPilot {
    using System.Diagnostics;
    using System.Drawing;
    using System.IO;
    using System.Threading;
    using System.Windows.Forms;

    // No PowerShell callbacks on the tray thread. Only the engine changes the display.
    public sealed class ResidentTray : IDisposable {
        readonly string root;
        readonly EventWaitHandle stop;
        readonly bool laptop;
        readonly Thread thread;
        volatile bool closing;
        const string Prefix = @"Local\StretchPilot11_";

        public ResidentTray(string folder, EventWaitHandle signal, bool panel) {
            root = folder;
            stop = signal;
            laptop = panel;
            thread = new Thread(Run);
            thread.IsBackground = true;
            thread.SetApartmentState(ApartmentState.STA);
            thread.Start();
        }
        public static bool Ready(int id, bool panel) {
            EventWaitHandle handle;
            if (!EventWaitHandle.TryOpenExisting(Prefix + id + (panel ? "L" : "S"), out handle)) return false;
            using (handle) return handle.WaitOne(0);
        }
        static bool DashboardPresent() {
            Mutex gate;
            if (!Mutex.TryOpenExisting(@"Local\StretchPilotDashboard", out gate)) return false;
            gate.Dispose();
            return true;
        }
        void Run() {
            try { Loop(); }
            catch (Exception) {
                // If a detached tray fails, restore through the normal engine path.
                try { if (!closing && !DashboardPresent()) stop.Set(); } catch { }
            }
        }
        void Loop() {
            using (var process = Process.GetCurrentProcess())
            using (var icon = new Icon(Path.Combine(root,"Pilot.ico"),32,32))
            using (var menu = new ContextMenuStrip())
            using (var tray = new NotifyIcon())
            using (var timer = new System.Windows.Forms.Timer())
            using (var ready = new EventWaitHandle(false, EventResetMode.ManualReset,
                Prefix + process.Id + (laptop ? "L" : "S"))) {
                tray.Text = "StretchPilot | Detection active";
                tray.Icon = icon;
                tray.ContextMenuStrip = menu;
                DateTime retry = DateTime.MinValue;
                Action open = delegate {
                    if (closing || DateTime.UtcNow < retry) return;
                    try {
                        var info = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,@"WindowsPowerShell\v1.0\powershell.exe"),
                            "-NoProfile -STA -WindowStyle Hidden -File \"" + Path.Combine(root,"Dashboard.ps1") + "\" -Reopen");
                        info.UseShellExecute = false;
                        info.CreateNoWindow = true;
                        info.WorkingDirectory = root;
                        using (Process child = Process.Start(info)) { }
                        retry = DateTime.UtcNow.AddSeconds(3);
                    } catch {
                        tray.ShowBalloonTip(5000,"StretchPilot","Open the app from the Start menu.",ToolTipIcon.Info);
                    }
                };
                menu.Items.Add("Open StretchPilot").Click += delegate { open(); };
                tray.MouseClick += delegate(object sender, MouseEventArgs e) { if(e.Button == MouseButtons.Left) open(); };
                const string label = "Measure tray usage (30 seconds)";
                var measure = menu.Items.Add(label);
                var result = menu.Items.Add("");
                result.Enabled = false;
                result.Visible = false;
                var elapsed = new Stopwatch();
                double baseline = 0;
                measure.Click += delegate {
                    process.Refresh();
                    baseline = process.TotalProcessorTime.TotalSeconds;
                    elapsed.Restart();
                    measure.Enabled = false;
                    measure.Text = "Measuring... Leave dashboard closed";
                    result.Visible = false;
                };
                menu.Items.Add("Stop, restore and exit").Click += delegate { if (!closing) stop.Set(); };
                timer.Interval = 750;
                timer.Tick += delegate {
                    if (closing) { ready.Reset(); tray.Visible = false; Application.ExitThread(); return; }
                    bool hidden = !DashboardPresent();
                    if (tray.Visible != hidden) tray.Visible = hidden;
                    if (!ready.WaitOne(0)) ready.Set();
                    if (!elapsed.IsRunning || (hidden && elapsed.Elapsed.TotalSeconds < 30)) return;
                    elapsed.Stop();
                    measure.Enabled = true;
                    measure.Text = label;
                    if (!hidden) return;
                    process.Refresh();
                    double cpu = (process.TotalProcessorTime.TotalSeconds - baseline) * 100 /
                        (Environment.ProcessorCount * elapsed.Elapsed.TotalSeconds);
                    result.Text = String.Format("CPU {0:F2}%   /   Private {1:F1} MiB",cpu,process.PrivateMemorySize64/1048576.0);
                    result.Visible = true;
                    tray.ShowBalloonTip(8000,"StretchPilot tray usage",result.Text,ToolTipIcon.Info);
                };
                timer.Start();
                Application.Run();
            }
        }
        public void Dispose() {
            closing = true;
            thread.Join(1600);
        }
    }
}
