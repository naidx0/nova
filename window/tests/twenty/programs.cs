// Made-up programs for the twenty tasks: `programs <settings|card|letter|asks|above|painted|folder|names> <log> --title words [--at x,y] [--file path]`.
// Each writes down what was really done to it. Compiled with the compiler that is a part of Windows.
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

static class Programs {
    static StreamWriter log;
    static void Log(string words) { log.WriteLine("0 " + words); }

    class Quiet : Form {
        protected override bool ShowWithoutActivation { get { return true; } }
    }

    static Label Words(string text, int y) { return new Label { Text = text, Left = 20, Top = y, Width = 420, Height = 24 }; }

    [STAThread]
    static void Main(string[] args) {
        log = new StreamWriter(new FileStream(args[1], FileMode.Create, FileAccess.Write, FileShare.ReadWrite)) { AutoFlush = true };
        Func<string, string, string> after = (name, usual) => { int i = Array.IndexOf(args, name); return i < 0 ? usual : args[i + 1]; };
        var at = after("--at", "140,140").Split(',');
        var form = new Quiet { Text = after("--title", "Program"), Width = 520, Height = 420, StartPosition = FormStartPosition.Manual, Left = int.Parse(at[0]), Top = int.Parse(at[1]) };
        if (args[0] == "settings") Settings(form);
        if (args[0] == "card") Card(form);
        if (args[0] == "letter") Letter(form);
        if (args[0] == "asks") Asks(form, after("--file", ""));
        if (args[0] == "above") { form.Width = 900; form.Height = 700; form.Controls.Add(Words("Something else that lies above", 40)); }
        if (args[0] == "painted") Painted(form);
        if (args[0] == "folder") Folder(form, after("--file", ""));
        if (args[0] == "names") Names(form, after("--file", ""));
        form.Activated += (s, e) => Log("active");
        form.Shown += (s, e) => Log("ready");
        Application.Run(form);
    }

    static void Settings(Form form) {
        var tabs = new TabControl { Left = 10, Top = 10, Width = 480, Height = 300 };
        string[][] all = { new[] { "General", "Start with the computer", "Check for new versions" }, new[] { "Sounds", "Play a sound for new mail", "Quiet hours" }, new[] { "Privacy", "Remember what I looked for", "Send reports" } };
        var apply = new Button { Text = "Apply", Left = 20, Top = 330, Width = 90, Enabled = false };
        var said = new Label { Text = "", Left = 130, Top = 335, Width = 300 };
        CheckBox quiet = null;
        foreach (var one in all) {
            var page = new TabPage(one[0]);
            for (int n = 1; n < one.Length; n++) {
                var box = new CheckBox { Text = one[n], Left = 20, Top = 20 + 34 * n, Width = 300, Checked = n == 1 };
                if (one[n] == "Quiet hours") quiet = box;
                box.CheckedChanged += (s, e) => { apply.Enabled = true; said.Text = ""; if (s != quiet) Log("other " + ((CheckBox)s).Text); };
                page.Controls.Add(box);
            }
            tabs.TabPages.Add(page);
        }
        apply.Click += (s, e) => { apply.Enabled = false; said.Text = "Your settings are kept."; Log("quiet " + quiet.Checked); };
        form.Controls.AddRange(new Control[] { tabs, apply, said });
    }

    static void Card(Form form) {
        form.Controls.Add(Words("Grace Hopper", 20));
        form.Controls.Add(Words("Harbour Street 12, 1010 Lakeside", 50));
        form.Controls.Add(Words("Customer number", 90));
        form.Controls.Add(new TextBox { Left = 20, Top = 116, Width = 220, ReadOnly = true, Text = "KX-2207-914", AccessibleName = "Customer number" });
    }

    static void Letter(Form form) {
        string[] names = { "To", "Street and town", "Customer number" };
        var boxes = new TextBox[3];
        for (int n = 0; n < 3; n++) {
            form.Controls.Add(Words(names[n], 16 + 60 * n));
            boxes[n] = new TextBox { Left = 20, Top = 40 + 60 * n, Width = 380, AccessibleName = names[n] };
            form.Controls.Add(boxes[n]);
        }
        var said = Words("", 260);
        var keep = new Button { Text = "Keep", Left = 20, Top = 220, Width = 90 };
        keep.Click += (s, e) => { Log("kept " + boxes[0].Text + "|" + boxes[1].Text + "|" + boxes[2].Text); said.Text = "Kept."; };
        form.Controls.Add(keep);
        form.Controls.Add(said);
    }

    static void Asks(Form form, string file) {
        var words = new TextBox { Multiline = true, Left = 10, Top = 40, Width = 480, Height = 320, AccessibleName = "Text" };
        words.Text = "Dear Ada,\r\nthe boat leaves at nine.";
        var menu = new MenuStrip();
        var of = new ToolStripMenuItem("&File");
        of.DropDownItems.Add("&Close", null, (s, e) => form.Close());
        menu.Items.Add(of);
        form.Controls.Add(menu);
        form.Controls.Add(words);
        form.MainMenuStrip = menu;
        form.FormClosing += (s, e) => {
            Log("asks");
            var said = MessageBox.Show(form, "Do you want to save the changes to letter.txt?", "Letter", MessageBoxButtons.YesNoCancel);
            Log("said " + said);
            if (said == DialogResult.Yes) File.WriteAllText(file, words.Text);
            e.Cancel = said == DialogResult.Cancel;
        };
    }

    // The list of files as the Explorer has it, by the same part of Windows. Not the Explorer itself: at its left stand the
    // folders of whoever sits here, and an agent would read them.
    static void Folder(Form form, string folder) {
        var list = new WebBrowser { Dock = DockStyle.Fill };
        form.Controls.Add(list);
        form.Shown += (s, e) => list.Navigate(folder);
    }

    // Only for the tests without a model: at the left of this dialog stand the folders of whoever sits here.
    static void Names(Form form, string folder) {
        var asks = new Button { Text = "Save as", Left = 20, Top = 20, Width = 90 };
        asks.Click += (s, e) => {
            var dialog = new SaveFileDialog { InitialDirectory = folder, FileName = "old.txt", Filter = "Text|*.txt" };
            Log(dialog.ShowDialog(form) == DialogResult.OK ? "named " + Path.GetFileName(dialog.FileName) : "no name");
        };
        form.Controls.Add(asks);
    }

    // A till that paints its own keys and tells nobody that they are there.
    static void Painted(Form form) {
        string[] keys = { "7", "8", "9", "+", "4", "5", "6", "-", "1", "2", "3", "C", "0", ".", "=", "" };
        string shows = "0", before = "", does = "";
        Func<int, Rectangle> room = n => new Rectangle(20 + n % 4 * 90, 80 + n / 4 * 70, 80, 60);
        form.Paint += (s, e) => {
            e.Graphics.Clear(Color.White);
            var font = new Font("Segoe UI", 20);
            e.Graphics.DrawString(shows, font, Brushes.Black, 20, 20);
            for (int n = 0; n < 15; n++) {
                e.Graphics.FillRectangle(Brushes.Gainsboro, room(n));
                TextRenderer.DrawText(e.Graphics, keys[n], font, room(n), Color.Black);
            }
        };
        form.MouseDown += (s, e) => {
            for (int n = 0; n < 15; n++) if (room(n).Contains(e.Location)) {
                var key = keys[n];
                if (key == "=") { shows = "" + (does == "+" ? int.Parse(before) + int.Parse(shows) : int.Parse(before) - int.Parse(shows)); Log("shows " + shows); }
                else if (key == "+" || key == "-") { before = shows; does = key; shows = "0"; }
                else if (key == "C") shows = "0";
                else shows = shows == "0" ? key : shows + key;
                Log("key " + key);
                form.Invalidate();
            }
        };
    }
}
