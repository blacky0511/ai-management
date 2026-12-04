using System;
using System.Diagnostics;
using System.IO;
using System.Net.Sockets;
using System.Threading;
using System.Windows.Forms;

internal static class Program
{
    private const string Host = "127.0.0.1";
    private const int Port = 8787;
    private const string Url = "http://127.0.0.1:8787/";
    private const string ServerTaskName = "V2-ScoutHQ-Server";
    private static readonly string[] CompanionTasks = { "V2-ScoutHQ-Telegram", "V2-ScoutHQ-Tunnel" };
    private const string DefaultOpsDir = @"C:\Users\앤기브마케팅\workspace\ai-management\v2\ops";

    [STAThread]
    private static int Main(string[] args)
    {
        bool checkOnly = false;
        bool noBrowser = false;
#if RESTART_MODE
        bool forceRestart = true;
#else
        bool forceRestart = false;
#endif
        foreach (string a in args)
        {
            if (string.Equals(a, "--check-only", StringComparison.OrdinalIgnoreCase)) checkOnly = true;
            if (string.Equals(a, "--no-browser", StringComparison.OrdinalIgnoreCase)) noBrowser = true;
            if (string.Equals(a, "--restart", StringComparison.OrdinalIgnoreCase)) forceRestart = true;
        }

        if (forceRestart && !checkOnly)
        {
            StopExistingServer();
            WaitForPortClosed(Host, Port, 3500);
        }
        else if (IsPortOpen(Host, Port, 350))
        {
            if (!checkOnly && !noBrowser) OpenBrowser(Url);
            return 0;
        }

        if (checkOnly) return 2;

        // 1) Try registered Windows Scheduled Task first (keeps background watchdog & logs consistent).
        RunHidden("schtasks.exe", "/run /tn \"" + ServerTaskName + "\"", 4000);
        foreach (string task in CompanionTasks)
        {
            RunHidden("schtasks.exe", "/run /tn \"" + task + "\"", 2000);
        }

        if (WaitForPort(Host, Port, 4500))
        {
            if (!noBrowser) OpenBrowser(Url);
            return 0;
        }

        // 2) Fallback: run start-v2-server.ps1 directly in a hidden PowerShell process.
        string opsDir = ResolveOpsDir();
        string startScript = Path.Combine(opsDir, "start-v2-server.ps1");
        if (!File.Exists(startScript))
        {
            MessageBox.Show(
                "V2 사령부 실행 스크립트를 찾지 못했습니다.\n\n경로: " + startScript,
                "조사병단 사령부 V2",
                MessageBoxButtons.OK,
                MessageBoxIcon.Error
            );
            return 1;
        }

        StartDetached(
            "powershell.exe",
            "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"" + startScript + "\"",
            Path.GetDirectoryName(opsDir) ?? opsDir
        );

        if (WaitForPort(Host, Port, 10000))
        {
            if (!noBrowser) OpenBrowser(Url);
            return 0;
        }

        MessageBox.Show(
            "V2 사령부 서버(127.0.0.1:8787)가 15초 안에 응답하지 않았습니다.\n\n로그를 확인해 주세요:\n" + Path.Combine(opsDir, "server.log"),
            "조사병단 사령부 V2",
            MessageBoxButtons.OK,
            MessageBoxIcon.Warning
        );
        return 1;
    }

    private static string ResolveOpsDir()
    {
        string envDir = Environment.GetEnvironmentVariable("V2_HQ_OPS_DIR");
        if (!string.IsNullOrWhiteSpace(envDir) && Directory.Exists(envDir)) return envDir;

        string baseDir = AppDomain.CurrentDomain.BaseDirectory;
        if (File.Exists(Path.Combine(baseDir, "start-v2-server.ps1"))) return baseDir;

        return DefaultOpsDir;
    }

    private static bool IsPortOpen(string host, int port, int timeoutMs)
    {
        try
        {
            using (var client = new TcpClient())
            {
                IAsyncResult ar = client.BeginConnect(host, port, null, null);
                if (!ar.AsyncWaitHandle.WaitOne(timeoutMs, false)) return false;
                client.EndConnect(ar);
                return true;
            }
        }
        catch
        {
            return false;
        }
    }

    private static bool WaitForPort(string host, int port, int totalMs)
    {
        var sw = Stopwatch.StartNew();
        while (sw.ElapsedMilliseconds < totalMs)
        {
            if (IsPortOpen(host, port, 300)) return true;
            Thread.Sleep(250);
        }
        return IsPortOpen(host, port, 300);
    }

    private static void WaitForPortClosed(string host, int port, int totalMs)
    {
        var sw = Stopwatch.StartNew();
        while (sw.ElapsedMilliseconds < totalMs)
        {
            if (!IsPortOpen(host, port, 250)) return;
            Thread.Sleep(200);
        }
    }

    private static void StopExistingServer()
    {
        RunHidden("schtasks.exe", "/end /tn \"" + ServerTaskName + "\"", 3000);
        RunHidden("schtasks.exe", "/end /tn \"V2-ScoutHQ-Telegram\"", 2000);
        try
        {
            foreach (Process p in Process.GetProcessesByName("v2-core"))
            {
                try
                {
                    p.Kill();
                    p.WaitForExit(2000);
                }
                catch
                {
                    // Ignore already-exited or inaccessible processes.
                }
                finally
                {
                    p.Dispose();
                }
            }
        }
        catch
        {
            // Ignore process enumeration errors.
        }
    }

    private static void RunHidden(string fileName, string arguments, int waitMs)
    {
        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = fileName,
                Arguments = arguments,
                UseShellExecute = false,
                CreateNoWindow = true,
                WindowStyle = ProcessWindowStyle.Hidden,
            };
            using (Process p = Process.Start(psi))
            {
                if (p != null) p.WaitForExit(waitMs);
            }
        }
        catch
        {
            // Ignore; fallback path will start the PowerShell script directly.
        }
    }

    private static void StartDetached(string fileName, string arguments, string workingDir)
    {
        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = fileName,
                Arguments = arguments,
                WorkingDirectory = workingDir,
                UseShellExecute = false,
                CreateNoWindow = true,
                WindowStyle = ProcessWindowStyle.Hidden,
            };
            Process.Start(psi);
        }
        catch
        {
            // WaitForPort will surface the failure message.
        }
    }

    private static void OpenBrowser(string url)
    {
        try
        {
            Process.Start(new ProcessStartInfo
            {
                FileName = url,
                UseShellExecute = true,
            });
        }
        catch
        {
            MessageBox.Show(
                "서버는 켜졌지만 브라우저를 자동으로 열지 못했습니다.\n직접 접속해 주세요: " + url,
                "조사병단 사령부 V2",
                MessageBoxButtons.OK,
                MessageBoxIcon.Information
            );
        }
    }
}
