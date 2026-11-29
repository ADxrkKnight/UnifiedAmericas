using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

internal static class VertexSetup
{
    private static readonly Assembly Payload = Assembly.GetExecutingAssembly();

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length > 0)
        {
            if (args.Length < 2 || args[0] != "--quiet-install") return 2;
            try { Install(args[1], Array.IndexOf(args, "--diagnostics") >= 0, Array.IndexOf(args, "--updates") >= 0); return 0; }
            catch (Exception error) { Console.Error.WriteLine(error.Message); return 1; }
        }
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(CreateWizard());
        return 0;
    }

    private static void Install(string folder, bool diagnostics, bool updates)
    {
        if (diagnostics && !HasDiagnostics()) throw new IOException("Diagnostics are unavailable in this package.");
        if (string.IsNullOrWhiteSpace(folder) || !Path.IsPathRooted(folder)) throw new IOException("Choose a full installation path.");
        string target = Path.GetFullPath(folder.Trim()).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        string parent = Path.GetDirectoryName(target);
        if (string.IsNullOrEmpty(parent) || Directory.Exists(target) || File.Exists(target))
            throw new IOException("Choose a new folder to keep your existing installation safe.");

        Directory.CreateDirectory(parent);
        string stage = Path.Combine(parent, ".vertex-setup-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        try
        {
            foreach (string resource in Payload.GetManifestResourceNames())
            {
                if (resource == "diagnostics.exe" || (diagnostics && resource == "bin/victory.exe")) continue;
                Extract(stage, resource, resource);
            }
            if (diagnostics) Extract(stage, "diagnostics.exe", "bin/victory.exe");
            Directory.CreateDirectory(Path.Combine(stage, "data"));
            Directory.CreateDirectory(Path.Combine(stage, "cache"));
            File.WriteAllText(Path.Combine(stage, "vertex-updates.json"),
                "{\"AutoUpdate\":" + (updates ? "true" : "false") +
                ",\"Flavor\":\"" + (diagnostics ? "diagnostics" : "standard") + "\",\"Version\":\"\"}");
            Directory.Move(stage, target);
        }
        finally
        {
            if (Directory.Exists(stage)) Directory.Delete(stage, true);
        }
    }

    private static void Extract(string stage, string resource, string relativePath)
    {
        string file = Path.Combine(stage, relativePath);
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        using (var input = Payload.GetManifestResourceStream(resource))
        using (var output = new FileStream(file, FileMode.CreateNew, FileAccess.Write))
            input.CopyTo(output);
    }

    private static bool HasDiagnostics()
    {
        return Array.IndexOf(Payload.GetManifestResourceNames(), "diagnostics.exe") >= 0;
    }

    private static Form CreateWizard()
    {
        var form = new Form { Text = "Vertex Setup", ClientSize = new Size(550, 286),
            StartPosition = FormStartPosition.CenterScreen, FormBorderStyle = FormBorderStyle.FixedDialog,
            MaximizeBox = false, Font = new Font("Segoe UI", 9) };
        var title = new Label { Text = "Install Vertex", Font = new Font("Segoe UI", 19) };
        title.SetBounds(20, 16, 510, 40);
        var label = new Label { Text = "Installation folder" };
        label.SetBounds(22, 72, 490, 23);
        var folder = new TextBox { Text = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Vertex", "App") };
        folder.SetBounds(22, 96, 410, 26);
        var browse = new Button { Text = "Browse..." };
        browse.SetBounds(440, 94, 87, 28);
        browse.Click += delegate {
            using (var dialog = new FolderBrowserDialog { Description = "Choose the parent folder for Vertex" })
                if (dialog.ShowDialog(form) == DialogResult.OK)
                    folder.Text = Path.Combine(dialog.SelectedPath, "Vertex");
        };
        var diag = new CheckBox { Text = "Install the diagnostics engine", Visible = HasDiagnostics() };
        diag.SetBounds(22, 135, 510, 25);
        var updates = new CheckBox { Text = "Check for engine updates when opening Vertex" };
        updates.SetBounds(22, 164, 510, 25);
        var status = new Label { Text = "Choose your game executable in Vertex Launcher after setup." };
        status.SetBounds(22, 204, 510, 25);
        var install = new Button { Text = "Install" };
        install.SetBounds(330, 242, 100, 30);
        var close = new Button { Text = "Close", DialogResult = DialogResult.Cancel };
        close.SetBounds(437, 242, 90, 30);
        bool installed = false;
        install.Click += delegate {
            try
            {
                if (!installed)
                {
                    Install(folder.Text, diag.Checked, updates.Checked);
                    installed = true;
                    folder.ReadOnly = true;
                    browse.Enabled = diag.Enabled = updates.Enabled = false;
                    install.Text = "Open Vertex";
                    status.Text = updates.Checked ? "Installed. Use Start-Vertex.cmd to check for updates." : "Vertex is installed.";
                    return;
                }
                string executable = Path.Combine(folder.Text, updates.Checked ? "Start-Vertex.cmd" : "Vertex-Launcher.exe");
                Process.Start(new ProcessStartInfo(executable) { WorkingDirectory = folder.Text, UseShellExecute = true });
                form.Close();
            }
            catch (Exception error)
            {
                MessageBox.Show(form, error.Message, form.Text, MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        };
        form.Controls.AddRange(new Control[] { title, label, folder, browse, diag, updates, status, install, close });
        form.AcceptButton = install;
        form.CancelButton = close;
        return form;
    }
}
