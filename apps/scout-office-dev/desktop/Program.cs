using System.Diagnostics;
using System.Text.Json;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace ScoutOffice;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new OfficeWindow());
    }
}

internal sealed record OfficeInstall(string Python, string Reader, string Release);

internal sealed class OfficeWindow : Form
{
    private readonly WebView2 view = new() { Dock = DockStyle.Fill, Visible = false };
    private readonly Label status = new() {
        Text = "업무판을 여는 중입니다.", Dock = DockStyle.Fill,
        TextAlign = ContentAlignment.MiddleCenter, AutoSize = false
    };
    private readonly ToolStripMenuItem openBrowser = new("브라우저에서 열기") { Enabled = false };
    private Process? reader;
    private bool closing;

    internal OfficeWindow()
    {
        Text = "조사병단 지휘소";
        Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        StartPosition = FormStartPosition.Manual;
        var menu = new MenuStrip();
        var display = new ToolStripMenuItem("보기");
        openBrowser.Click += (_, _) => {
            Process.Start(new ProcessStartInfo("https://scout.andgivemarketing.com/forest.html") { UseShellExecute = true });
        };
        display.DropDownItems.Add(openBrowser);
        display.DropDownItems.Add("새로 고침", null, (_, _) => view.CoreWebView2?.Reload());
        menu.Items.Add(display);
        MainMenuStrip = menu;
        Controls.Add(view);
        Controls.Add(status);
        Controls.Add(menu);
    }

    protected override void OnLoad(EventArgs e)
    {
        base.OnLoad(e);
        var area = Screen.FromPoint(Cursor.Position).WorkingArea;
        double scale = DeviceDpi / 96d;
        const double windowAspect = 2.0;
        int width = (int)(.96 * Math.Min(area.Width, area.Height * windowAspect));
        int height = (int)(width / windowAspect);
        MinimumSize = new Size(Math.Min(area.Width, (int)(720 * scale)), Math.Min(area.Height, (int)(420 * scale)));
        Bounds = new Rectangle(area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 2, width, height);
    }

    protected override async void OnShown(EventArgs e)
    {
        base.OnShown(e);
        try
        {
            var install = JsonSerializer.Deserialize<OfficeInstall>(
                File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "office.json")));
            if (install is null || !File.Exists(install.Python) || !File.Exists(install.Reader) || !File.Exists(install.Release))
                throw new InvalidOperationException("설치된 업무판 파일을 찾을 수 없습니다.");
            var start = new ProcessStartInfo(install.Python) {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
                RedirectStandardOutput = true, WorkingDirectory = Path.GetDirectoryName(install.Reader)!
            };
            foreach (var arg in new[] {"-E", "-s", "-B", "-u", "-X", "utf8", install.Reader, "--desktop-host", "--release", install.Release})
                start.ArgumentList.Add(arg);
            reader = Process.Start(start) ?? throw new InvalidOperationException("업무판을 시작할 수 없습니다.");
            string? line = await reader.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(20));
            if (closing) return;
            if (!Uri.TryCreate(line, UriKind.Absolute, out var url) || url.Scheme != "http" ||
                url.Host != "127.0.0.1" || url.UserInfo.Length != 0 || url.PathAndQuery != "/forest.html")
                throw new InvalidOperationException("업무판의 로컬 주소를 확인할 수 없습니다.");
            string profile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                          "ScoutOffice", "WebView2");
            var env = await CoreWebView2Environment.CreateAsync(null, profile);
            if (closing) return;
            await view.EnsureCoreWebView2Async(env);
            if (closing) return;
            var core = view.CoreWebView2;
            core.Settings.AreHostObjectsAllowed = false;
            core.Settings.IsWebMessageEnabled = false;
            core.NavigationStarting += (_, nav) => {
                nav.Cancel = !Uri.TryCreate(nav.Uri, UriKind.Absolute, out var next) ||
                             next.Scheme != url.Scheme || next.Authority != url.Authority || next.UserInfo.Length != 0;
            };
            core.NewWindowRequested += (_, args) => args.Handled = true;
            core.PermissionRequested += (_, args) => args.State = CoreWebView2PermissionState.Deny;
            core.DownloadStarting += (_, args) => args.Cancel = true;
            core.NavigationCompleted += (_, nav) => {
                if (nav.IsSuccess) {
                    status.Hide();
                    view.Show();
                    openBrowser.Enabled = true;
                } else if (nav.WebErrorStatus != CoreWebView2WebErrorStatus.OperationCanceled) {
                    status.Text = "업무판을 열지 못했습니다. 보기 메뉴에서 새로 고침해 주세요.";
                    view.Hide();
                    status.Show();
                }
            };
            core.Navigate(url.AbsoluteUri);
        }
        catch (Exception error) when (!closing)
        {
            status.Text = "업무판을 시작할 수 없습니다.\n" + error.Message;
        }
        catch (Exception) when (closing) { }
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        closing = true;
        reader?.StandardInput.Close();
        reader?.Dispose();
        base.OnFormClosed(e);
    }
}
