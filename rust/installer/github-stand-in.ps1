# The parts of rehearse-update.ps1 that change nothing on a PC: a small HTTPS server that answers like GitHub,
# its certificate, and a look at the windows of a program. Loading this file starts nothing.
Add-Type -IgnoreWarnings -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Net;
using System.Net.Security;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Security.Authentication;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Threading;

public class StandInAnswer {
  public int Status = 200;
  public string Location = "";
  public byte[] Body = new byte[0];
  public int Send = -1;    // bytes that are really sent, or -1 for all
  public bool Hold;        // stop after half of them until Release is set
}
public class StandInServer {
  readonly TcpListener listener;
  readonly X509Certificate2 certificate;
  readonly object gate = new object();
  readonly List<string> requests = new List<string>();
  readonly List<string> problems = new List<string>();
  Dictionary<string, StandInAnswer> answers = new Dictionary<string, StandInAnswer>();
  public readonly ManualResetEvent Holding = new ManualResetEvent(false);
  public readonly ManualResetEvent Release = new ManualResetEvent(false);

  public StandInServer(X509Certificate2 certificate, int port) {
    this.certificate = certificate;
    listener = new TcpListener(IPAddress.Loopback, port);
    listener.Server.ExclusiveAddressUse = true;
    listener.Start();
    Thread accept = new Thread(Accept);
    accept.IsBackground = true;
    accept.Start();
  }
  public int Port { get { return ((IPEndPoint)listener.LocalEndpoint).Port; } }
  public void Stop() { Release.Set(); listener.Stop(); }
  // New answers, and an empty list of requests.
  public void Play(Dictionary<string, StandInAnswer> next) {
    lock (gate) { answers = next; requests.Clear(); Holding.Reset(); Release.Reset(); }
  }
  public string[] Requests() { lock (gate) { return requests.ToArray(); } }
  public string[] Problems() { lock (gate) { return problems.ToArray(); } }

  void Accept() {
    while (true) {
      TcpClient client;
      try { client = listener.AcceptTcpClient(); } catch { return; }
      Thread serve = new Thread(delegate() { Serve(client); });
      serve.IsBackground = true;
      serve.Start();
    }
  }
  void Serve(TcpClient client) {
    string what = "connection";
    try {
      using (client)
      using (SslStream stream = new SslStream(client.GetStream(), false)) {
        client.ReceiveTimeout = 15000;
        client.SendTimeout = 15000;
        stream.AuthenticateAsServer(certificate, false, SslProtocols.Tls12, false);
        StringBuilder head = new StringBuilder();
        while (!head.ToString().EndsWith("\r\n\r\n")) {
          int one = stream.ReadByte();
          if (one < 0 || head.Length > 16384) return;
          head.Append((char)one);
        }
        string[] lines = head.ToString().Split(new string[] { "\r\n" }, StringSplitOptions.None);
        string host = "";
        foreach (string line in lines)
          if (line.StartsWith("Host:", StringComparison.OrdinalIgnoreCase)) host = line.Substring(5).Trim();
        what = host + lines[0].Split(' ')[1];
        StandInAnswer answer;
        lock (gate) {
          requests.Add(what);
          if (!answers.TryGetValue(what, out answer)) { answer = new StandInAnswer(); answer.Status = 404; }
        }
        string text = "HTTP/1.1 " + answer.Status + " Stand-in\r\nContent-Length: " + answer.Body.Length + "\r\nConnection: close\r\n";
        if (answer.Location != "") text += "Location: " + answer.Location + "\r\n";
        byte[] start = Encoding.ASCII.GetBytes(text + "\r\n");
        stream.Write(start, 0, start.Length);
        int total = answer.Send < 0 ? answer.Body.Length : answer.Send;
        int first = answer.Hold ? total / 2 : total;
        stream.Write(answer.Body, 0, first);
        stream.Flush();
        if (answer.Hold) {
          Holding.Set();
          Release.WaitOne(10000);
          stream.Write(answer.Body, first, total - first);
          stream.Flush();
        }
        if (total == answer.Body.Length) try { stream.ShutdownAsync().Wait(2000); } catch { }
      }
    } catch (Exception e) {
      lock (gate) { problems.Add(what + ": " + e.GetBaseException().Message); }
    }
  }
}
public static class StandInWindows {
  delegate bool Each(IntPtr window, IntPtr extra);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr extra);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int size);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr size, StringBuilder text, uint flags, uint time, out IntPtr result);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr window, int id);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr canvas, uint flags);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, int[] edges);
  public static IntPtr[] Of(int process) {
    List<IntPtr> found = new List<IntPtr>();
    EnumWindows(delegate(IntPtr window, IntPtr extra) {
      uint owner;
      GetWindowThreadProcessId(window, out owner);
      if (owner == (uint)process) found.Add(window);
      return true;
    }, IntPtr.Zero);
    return found.ToArray();
  }
  public static string Class(IntPtr window) { StringBuilder text = new StringBuilder(256); GetClassNameW(window, text, 256); return text.ToString(); }
  // Gives up after two seconds if the program does not respond.
  public static string Text(IntPtr window) {
    StringBuilder text = new StringBuilder(2048);
    IntPtr result;
    SendMessageTimeoutW(window, 13, (IntPtr)2048, text, 2, 2000, out result);
    return text.ToString();
  }
  public static IntPtr Item(IntPtr window, int id) { return GetDlgItem(window, id); }
  public static bool Enabled(IntPtr window, int id) { IntPtr item = GetDlgItem(window, id); return item != IntPtr.Zero && IsWindowEnabled(item); }
  public static bool Post(IntPtr window, int message, int value) { return PostMessageW(window, (uint)message, (IntPtr)value, IntPtr.Zero); }
  public static int[] Size(IntPtr window) { int[] edges = new int[4]; GetWindowRect(window, edges); return new int[] { edges[2] - edges[0], edges[3] - edges[1] }; }
}
'@

# Exists only in memory until someone adds it to a store. Dispose removes its key again.
function New-StandInCertificate([string[]]$names) {
  $key=[Security.Cryptography.RSA]::Create(2048)
  try {
    $request=[Security.Cryptography.X509Certificates.CertificateRequest]::new('CN=StretchPilot update rehearsal',$key,
      [Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $alternatives=[Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
    foreach ($name in $names) { $alternatives.AddDnsName($name) }
    $request.CertificateExtensions.Add($alternatives.Build())
    $use=[Security.Cryptography.OidCollection]::new()
    $null=$use.Add([Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.1')) # a web server
    $request.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($use,$false))
    $now=[DateTimeOffset]::UtcNow
    $made=$request.CreateSelfSigned($now.AddHours(-1),$now.AddHours(3))
    # Windows serves HTTPS only with a key that was imported.
    try { return [Security.Cryptography.X509Certificates.X509Certificate2]::new($made.Export('Pfx','rehearsal'),'rehearsal') } finally { $made.Dispose() }
  } finally { $key.Dispose() }
}

$releases='/AbidQayyumBaharuddin/StretchPilot/releases'
$assets='release-assets.githubusercontent.com'
$elsewhere='downloads.example.com'
function New-Answer([hashtable]$values) { return New-Object StandInAnswer -Property $values }
function Get-Sum([byte[]]$data) {
  $sha=[Security.Cryptography.SHA256]::Create()
  try { return [BitConverter]::ToString($sha.ComputeHash($data)).Replace('-','') } finally { $sha.Dispose() }
}
# What GitHub would answer for this release. Each case of the rehearsal changes one thing.
function New-Release([string]$version,[byte[]]$setup) {
  $file="$releases/download/$version/StretchPilot-Setup.exe"
  $sums="$(Get-Sum $setup)  StretchPilot-Setup.exe`r`n$('0'*64)  StretchPilot-Beta.exe`r`n"
  $play=[Collections.Generic.Dictionary[string,StandInAnswer]]::new()
  $play["github.com$releases/latest"]=New-Answer @{Status=302;Location="https://github.com$releases/tag/$version"}
  $play["github.com$releases/download/$version/SHA256.txt"]=New-Answer @{Status=302;Location="https://$assets/sums?sp=r&sig=rehearsal"}
  $play["$assets/sums?sp=r&sig=rehearsal"]=New-Answer @{Body=[Text.Encoding]::ASCII.GetBytes($sums)}
  $play["github.com$file"]=New-Answer @{Status=302;Location="https://$assets/setup?sp=r&sig=rehearsal"}
  $play["$assets/setup?sp=r&sig=rehearsal"]=New-Answer @{Body=$setup}
  return ,$play
}
