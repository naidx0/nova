// Windows of our own made with what .NET and Windows 10 have: `modern <wpf|forms|xaml> <log> --title words`.
// Compiled by the test with the compiler that is a part of Windows. The same log as the specimen in Rust.
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Interop;
using W = System.Windows;
using C = System.Windows.Controls;
using F = System.Windows.Forms;
using D = System.Drawing;
using X = Windows.UI.Xaml;
using XC = Windows.UI.Xaml.Controls;

static class Modern {
    static StreamWriter log;

    static void Log(string words) {
        log.WriteLine(Stopwatch.GetTimestamp() + " " + words);
    }

    [STAThread]
    static void Main(string[] args) {
        log = new StreamWriter(new FileStream(args[1], FileMode.Create, FileAccess.Write, FileShare.ReadWrite));
        log.AutoFlush = true;
        string title = args[Array.IndexOf(args, "--title") + 1];
        if (args[0] == "wpf") Wpf(title);
        if (args[0] == "forms") Forms(title);
        if (args[0] == "xaml") Xaml(title);
        if (args[0] == "moves") Moves(title);
    }

    static void Wpf(string title) {
        var all = new C.StackPanel { Margin = new W.Thickness(12) };
        var menu = new C.Menu();
        var file = new C.MenuItem { Header = "_File" };
        var save = new C.MenuItem { Header = "_Save as" };
        save.Click += (s, e) => Log("menu save");
        file.Items.Add(save);
        menu.Items.Add(file);
        all.Children.Add(menu);
        var name = new C.TextBox { Text = "Ada", Width = 220 };
        W.Automation.AutomationProperties.SetName(name, "Name");
        name.TextChanged += (s, e) => Log("text " + name.Text);
        all.Children.Add(name);
        var password = new C.PasswordBox { Password = "swordfish-77", Width = 220 };
        W.Automation.AutomationProperties.SetName(password, "Password");
        password.PasswordChanged += (s, e) => Log("password " + password.Password.Length);
        all.Children.Add(password);
        var remember = new C.CheckBox { Content = "Remember me" };
        remember.Checked += (s, e) => Log("remember True");
        // WPF does not say this when the box is ticked through the accessibility interface: see docs/proof/apps.md.
        remember.Click += (s, e) => Log("clicked");
        all.Children.Add(remember);
        var country = new C.ComboBox { Width = 220 };
        W.Automation.AutomationProperties.SetName(country, "Country");
        foreach (var one in new[] { "Austria", "Norway", "Portugal" }) country.Items.Add(new C.ComboBoxItem { Content = one });
        country.SelectionChanged += (s, e) => Log("country " + country.SelectedIndex);
        all.Children.Add(country);
        var loud = new C.Slider { Maximum = 100, Width = 220 };
        W.Automation.AutomationProperties.SetName(loud, "Loud");
        loud.ValueChanged += (s, e) => Log("loud " + loud.Value);
        all.Children.Add(loud);
        var fruits = new C.ListBox { Height = 110, Width = 220 };
        W.Automation.AutomationProperties.SetName(fruits, "Fruits");
        for (int n = 1; n <= 1000; n++) fruits.Items.Add("Fruit " + n);
        fruits.SelectionChanged += (s, e) => Log("fruit " + fruits.SelectedIndex);
        all.Children.Add(fruits);
        var said = new C.TextBlock { Text = "Not saved" };
        var button = new C.Button { Content = "Save", Width = 90 };
        button.Click += (s, e) => { said.Text = "Saved it"; Log("save"); };
        all.Children.Add(button);
        all.Children.Add(said);
        var bare = new C.Border { Background = W.Media.Brushes.SeaGreen, Height = 40 };
        bare.MouseDown += (s, e) => Log("bare");
        all.Children.Add(bare);
        var window = new W.Window { Title = title, Width = 420, Height = 520, Left = 140, Top = 140, Content = all, ShowActivated = false };
        window.WindowStartupLocation = W.WindowStartupLocation.Manual;
        window.Activated += (s, e) => Log("active");
        window.ContentRendered += (s, e) => Log("ready");
        new W.Application().Run(window);
    }

    class Quiet : F.Form {
        protected override bool ShowWithoutActivation { get { return true; } }
    }

    static void Forms(string title) {
        var window = new Quiet { Text = title, Width = 460, Height = 520, StartPosition = F.FormStartPosition.Manual, Left = 140, Top = 140 };
        var menu = new F.MenuStrip();
        var file = new F.ToolStripMenuItem("&File");
        file.DropDownItems.Add("&Save as", null, (s, e) => Log("menu save"));
        menu.Items.Add(file);
        var name = new F.TextBox { Text = "Ada", Left = 100, Top = 40, Width = 200, AccessibleName = "Name" };
        name.TextChanged += (s, e) => Log("text " + name.Text);
        var password = new F.TextBox { Text = "swordfish-77", Left = 100, Top = 70, Width = 200, AccessibleName = "Password", UseSystemPasswordChar = true };
        password.TextChanged += (s, e) => Log("password " + password.Text.Length);
        var remember = new F.CheckBox { Text = "Remember me", Left = 100, Top = 100, Width = 200 };
        remember.CheckedChanged += (s, e) => Log("remember " + remember.Checked);
        var country = new F.ComboBox { Left = 100, Top = 130, Width = 200, DropDownStyle = F.ComboBoxStyle.DropDownList, AccessibleName = "Country" };
        country.Items.AddRange(new object[] { "Austria", "Norway", "Portugal" });
        country.SelectedIndexChanged += (s, e) => Log("country " + country.SelectedIndex);
        var rows = new F.DataGridView { Left = 20, Top = 170, Width = 400, Height = 180, AllowUserToAddRows = false, AccessibleName = "Rows" };
        rows.Columns.Add("a", "Item");
        rows.Columns.Add("b", "Price");
        for (int n = 1; n <= 300; n++) rows.Rows.Add("Item " + n, n * 2);
        rows.SelectionChanged += (s, e) => { if (rows.CurrentRow != null) Log("row " + rows.CurrentRow.Index); };
        var said = new F.Label { Text = "Not saved", Left = 130, Top = 366, Width = 200 };
        var button = new F.Button { Text = "&Save", Left = 20, Top = 360, Width = 90 };
        // A dialog from a press is what breaks when the press was sent by a stranger who waits.
        button.Click += (s, e) => { said.Text = "Saved it"; Log("save"); };
        var asks = new F.Button { Text = "Ask", Left = 20, Top = 395, Width = 90 };
        asks.Click += (s, e) => Log("asked " + F.MessageBox.Show(window, "Really do it?", "Question", F.MessageBoxButtons.YesNo));
        window.Controls.AddRange(new F.Control[] { menu, name, password, remember, country, rows, button, said, asks });
        window.MainMenuStrip = menu;
        window.Activated += (s, e) => Log("active");
        window.Shown += (s, e) => Log("ready");
        F.Application.Run(window);
    }

    /// Keys with Ctrl, something that is dragged inside of it, and something that the system carries to whatever lies under the
    /// real pointer. The window takes all of the screen, so that it is always this one.
    static void Moves(string title) {
        var window = new Quiet { Text = title, StartPosition = F.FormStartPosition.Manual, Bounds = F.Screen.PrimaryScreen.Bounds, KeyPreview = true, AllowDrop = true };
        window.KeyDown += (s, e) => {
            if (e.KeyCode != F.Keys.ControlKey && e.KeyCode != F.Keys.ShiftKey) Log("key " + e.KeyCode + (e.Control ? " with Ctrl" : "") + (e.Shift ? " and Shift" : ""));
        };
        var menu = new F.MenuStrip();
        var file = new F.ToolStripMenuItem("&File");
        var save = new F.ToolStripMenuItem("&Save", null, (s, e) => Log("menu save"));
        save.ShortcutKeys = F.Keys.Control | F.Keys.S;
        file.DropDownItems.Add(save);
        menu.Items.Add(file);
        var card = new F.Button { Text = "Card", Left = 40, Top = 60, Width = 80, Height = 40 };
        var end = new F.Button { Text = "Done", Left = 300, Top = 200, Width = 80, Height = 40 };
        D.Point? held = null;
        card.MouseDown += (s, e) => { held = e.Location; Log("takes"); };
        card.MouseMove += (s, e) => {
            if (held == null || e.Button != F.MouseButtons.Left) return;
            card.Left += e.X - held.Value.X;
            card.Top += e.Y - held.Value.Y;
        };
        card.MouseUp += (s, e) => { held = null; Log("puts " + end.Bounds.Contains(card.Left + card.Width / 2, card.Top + card.Height / 2)); };
        var file2 = new F.Label { Text = "Parcel", Left = 40, Top = 300, Width = 80, Height = 40, AccessibleRole = F.AccessibleRole.PushButton, BackColor = D.Color.SeaGreen };
        file2.MouseMove += (s, e) => {
            if (e.Button == F.MouseButtons.Left) Log("carried " + file2.DoDragDrop("words", F.DragDropEffects.Copy));
        };
        window.DragEnter += (s, e) => e.Effect = F.DragDropEffects.Copy;
        window.DragDrop += (s, e) => Log("dropped");
        window.Controls.AddRange(new F.Control[] { menu, card, end, file2 });
        window.MainMenuStrip = menu;
        window.Activated += (s, e) => Log("active");
        window.Shown += (s, e) => { window.ActiveControl = end; Log("ready"); };
        F.Application.Run(window);
    }

    [ComImport, Guid("3cbcf1bf-2f76-4e9c-96ab-e84b37972554"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDesktopWindowXamlSourceNative {
        void AttachToWindow(IntPtr parent);
        IntPtr WindowHandle { get; }
    }

    [DllImport("user32.dll")]
    static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int wide, int high, uint how);

    static void Xaml(string title) {
        var window = new Quiet { Text = title, Width = 460, Height = 520, StartPosition = F.FormStartPosition.Manual, Left = 140, Top = 140 };
        var manager = X.Hosting.WindowsXamlManager.InitializeForCurrentThread();
        var source = new X.Hosting.DesktopWindowXamlSource();
        var native = (IDesktopWindowXamlSourceNative)(object)source;
        native.AttachToWindow(window.Handle);
        // Not as this computer has it: a dark window is as black as a password in a picture.
        var all = new XC.StackPanel { RequestedTheme = X.ElementTheme.Light, Background = new X.Media.SolidColorBrush(Windows.UI.Colors.White) };
        var name = new XC.TextBox { Text = "Ada", Header = "Name", Width = 260 };
        name.TextChanged += (s, e) => Log("text " + name.Text);
        all.Children.Add(name);
        var password = new XC.PasswordBox { Password = "swordfish-77", Header = "Password", Width = 260 };
        password.PasswordChanged += (s, e) => Log("password " + password.Password.Length);
        all.Children.Add(password);
        var remember = new XC.CheckBox { Content = "Remember me" };
        remember.Click += (s, e) => Log("remember " + remember.IsChecked);
        all.Children.Add(remember);
        var country = new XC.ComboBox { Header = "Country", Width = 260 };
        foreach (var one in new[] { "Austria", "Norway", "Portugal" }) country.Items.Add(new XC.ComboBoxItem { Content = one });
        country.SelectionChanged += (s, e) => Log("country " + country.SelectedIndex);
        all.Children.Add(country);
        var said = new XC.TextBlock { Text = "Not saved" };
        var button = new XC.Button { Content = "Save" };
        button.Click += (s, e) => { said.Text = "Saved it"; Log("save"); };
        all.Children.Add(button);
        all.Children.Add(said);
        source.Content = all;
        SetWindowPos(native.WindowHandle, IntPtr.Zero, 0, 0, 440, 470, 0x0040);
        window.Activated += (s, e) => Log("active");
        window.Shown += (s, e) => Log("ready");
        F.Application.Run(window);
    }
}
