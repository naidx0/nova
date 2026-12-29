// Six harder made-up Windows programs: `harder <invoice|ledger|sync|project|deploy|badge|queue> <log> --title words [--at x,y]`.
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

static class Harder {
    static StreamWriter log;
    static void Log(string words) { log.WriteLine("0 " + words); }

    class Quiet : Form {
        protected override bool ShowWithoutActivation { get { return true; } }
    }

    static Label Words(string text, int y) { return new Label { Text = text, Left = 20, Top = y, Width = 440, Height = 24 }; }

    [STAThread]
    static void Main(string[] args) {
        log = new StreamWriter(new FileStream(args[1], FileMode.Create, FileAccess.Write, FileShare.ReadWrite)) { AutoFlush = true };
        Func<string, string, string> after = (name, usual) => { int i = Array.IndexOf(args, name); return i < 0 ? usual : args[i + 1]; };
        var at = after("--at", "140,140").Split(',');
        var form = new Quiet { Text = after("--title", "Program"), Width = 540, Height = 440, StartPosition = FormStartPosition.Manual, Left = int.Parse(at[0]), Top = int.Parse(at[1]) };
        if (args[0] == "invoice") Invoice(form);
        if (args[0] == "ledger") Ledger(form);
        if (args[0] == "sync") Sync(form);
        if (args[0] == "project") Project(form);
        if (args[0] == "deploy") Deploy(form);
        if (args[0] == "badge") Badge(form);
        if (args[0] == "queue") Queue(form);
        form.Activated += (s, e) => Log("active");
        form.Shown += (s, e) => Log("ready");
        Application.Run(form);
    }

    // 7a. First of two sequential programs: read invoice details and press Mark read.
    static void Invoice(Form form) {
        form.Controls.Add(Words("Invoice code: INV-4092", 20));
        form.Controls.Add(Words("Total amount: 184.50", 52));
        var state = Words("Status: Unread", 90);
        var mark = new Button { Text = "Mark read", Left = 20, Top = 130, Width = 120 };
        mark.Click += (s, e) => { state.Text = "Status: Read"; mark.Enabled = false; Log("marked"); };
        form.Controls.AddRange(new Control[] { state, mark });
    }

    // 7b. Second of two sequential programs: TabControl with Entries tab.
    static void Ledger(Form form) {
        var tabs = new TabControl { Left = 10, Top = 10, Width = 500, Height = 360 };
        var overview = new TabPage("Overview");
        overview.Controls.Add(Words("Open the Entries tab to record a new invoice.", 20));
        var entries = new TabPage("Entries");
        entries.Controls.Add(Words("Invoice", 16));
        var inv = new TextBox { Left = 20, Top = 42, Width = 300, AccessibleName = "Invoice" };
        entries.Controls.Add(Words("Amount", 78));
        var amt = new TextBox { Left = 20, Top = 104, Width = 300, AccessibleName = "Amount" };
        var ver = new CheckBox { Text = "Verified", Left = 20, Top = 144, Width = 200 };
        var said = Words("", 224);
        var rec = new Button { Text = "Record", Left = 20, Top = 182, Width = 100 };
        rec.Click += (s, e) => {
            said.Text = "Recorded " + inv.Text;
            Log("recorded " + inv.Text + "|" + amt.Text + "|" + ver.Checked);
        };
        entries.Controls.AddRange(new Control[] { inv, amt, ver, rec, said });
        tabs.TabPages.AddRange(new TabPage[] { overview, entries });
        form.Controls.Add(tabs);
    }

    // 8. A modal dialog that comes by itself 1.1s after Start sync is pressed.
    static void Sync(Form form) {
        var status = Words("Ready to sync.", 20);
        var start = new Button { Text = "Start sync", Left = 20, Top = 56, Width = 110 };
        form.Controls.Add(Words("Note", 104));
        var note = new TextBox { Left = 20, Top = 130, Width = 340, AccessibleName = "Note", Enabled = false };
        var finish = new Button { Text = "Finish", Left = 20, Top = 172, Width = 100, Enabled = false };
        var timer = new Timer { Interval = 1100 };
        timer.Tick += (s, e) => {
            timer.Stop();
            var said = MessageBox.Show(form, "Keep local copy of config.ini?", "Sync conflict", MessageBoxButtons.YesNo);
            Log("conflict " + said);
            status.Text = said == DialogResult.Yes ? "Synced: kept local" : "Synced: took remote";
            note.Enabled = true;
            finish.Enabled = true;
        };
        start.Click += (s, e) => {
            start.Enabled = false;
            status.Text = "Syncing...";
            Log("started");
            timer.Start();
        };
        finish.Click += (s, e) => {
            finish.Enabled = false;
            status.Text = "Done.";
            Log("finished " + note.Text);
        };
        form.Controls.AddRange(new Control[] { status, start, note, finish });
    }

    // 9. 3-level MenuStrip (Tools > Export > Archive) opening a custom modal Form with fields.
    static void Project(Form form) {
        var status = Words("No archive created yet.", 60);
        var menu = new MenuStrip();
        var tools = new ToolStripMenuItem("&Tools");
        var export = new ToolStripMenuItem("&Export");
        export.DropDownItems.Add("&Archive", null, (s, e) => {
            var dlg = new Quiet { Text = "New archive", Width = 380, Height = 240, StartPosition = FormStartPosition.Manual, Left = form.Left + 60, Top = form.Top + 60 };
            dlg.Controls.Add(Words("Archive name", 14));
            var name = new TextBox { Left = 20, Top = 40, Width = 300, AccessibleName = "Archive name" };
            var logs = new CheckBox { Text = "Include logs", Left = 20, Top = 82, Width = 220 };
            var create = new Button { Text = "Create", Left = 20, Top = 124, Width = 90 };
            var cancel = new Button { Text = "Cancel", Left = 124, Top = 124, Width = 90 };
            create.Click += (cs, ce) => { Log("archive " + name.Text + "|" + logs.Checked); status.Text = "Created " + name.Text; dlg.Close(); };
            cancel.Click += (cs, ce) => { Log("cancel"); dlg.Close(); };
            dlg.Controls.AddRange(new Control[] { name, logs, create, cancel });
            dlg.ShowDialog(form);
        });
        tools.DropDownItems.Add(export);
        menu.Items.Add(tools);
        form.Controls.Add(menu);
        form.Controls.Add(status);
        form.MainMenuStrip = menu;
    }

    // 10. Form with late validation error (700ms) and retry.
    static void Deploy(Form form) {
        form.Controls.Add(Words("Service", 12));
        var svc = new TextBox { Left = 20, Top = 36, Width = 300, AccessibleName = "Service" };
        form.Controls.Add(Words("Port", 72));
        var port = new TextBox { Left = 20, Top = 96, Width = 180, AccessibleName = "Port" };
        form.Controls.Add(Words("Tag", 132));
        var tag = new TextBox { Left = 20, Top = 156, Width = 180, AccessibleName = "Tag" };
        var dry = new CheckBox { Text = "Dry run", Left = 20, Top = 196, Width = 180 };
        var go = new Button { Text = "Deploy", Left = 20, Top = 232, Width = 100 };
        var msg = Words("", 274);
        var timer = new Timer { Interval = 700 };
        timer.Tick += (s, e) => {
            timer.Stop();
            go.Enabled = true;
            if (port.Text.Trim() == "80") {
                Log("rejected 80");
                msg.Text = "Port 80 is reserved. Use port 8080.";
            } else {
                Log("deployed " + svc.Text.Trim() + "|" + port.Text.Trim() + "|" + tag.Text.Trim() + "|" + dry.Checked);
                msg.Text = "Deployed.";
            }
        };
        go.Click += (s, e) => { go.Enabled = false; msg.Text = "Checking..."; timer.Start(); };
        form.Controls.AddRange(new Control[] { svc, port, tag, dry, go, msg });
    }

    // 11. Painted color swatches + standard TextBox and Button in the same window.
    static void Badge(Form form) {
        string[] names = { "Red", "Blue", "Green", "Amber" };
        Color[] fills = { Color.IndianRed, Color.SteelBlue, Color.SeaGreen, Color.Goldenrod };
        string picked = "None";
        Func<int, Rectangle> tile = n => new Rectangle(20 + n * 115, 50, 100, 70);
        form.Paint += (s, e) => {
            var font = new Font("Segoe UI", 12, FontStyle.Bold);
            e.Graphics.DrawString("Color: " + picked, font, Brushes.Black, 20, 16);
            for (int n = 0; n < 4; n++) {
                using (var b = new SolidBrush(fills[n])) e.Graphics.FillRectangle(b, tile(n));
                if (picked == names[n]) e.Graphics.DrawRectangle(new Pen(Color.Black, 3), tile(n));
                TextRenderer.DrawText(e.Graphics, names[n], font, tile(n), Color.White);
            }
        };
        form.MouseDown += (s, e) => {
            for (int n = 0; n < 4; n++) if (tile(n).Contains(e.Location)) {
                picked = names[n];
                Log("color " + picked);
                form.Invalidate();
            }
        };
        form.Controls.Add(Words("Label", 150));
        var label = new TextBox { Left = 20, Top = 176, Width = 300, AccessibleName = "Label" };
        var said = Words("", 258);
        var save = new Button { Text = "Save badge", Left = 20, Top = 216, Width = 120 };
        save.Click += (s, e) => { said.Text = "Saved " + picked + ": " + label.Text; Log("saved " + picked + "|" + label.Text); };
        form.Controls.AddRange(new Control[] { label, save, said });
    }

    // 12. 600-item ListBox + enabled action button + modal confirm dialog.
    static void Queue(Form form) {
        var list = new ListBox { Left = 20, Top = 20, Width = 280, Height = 260, AccessibleName = "Jobs" };
        for (int n = 1; n <= 600; n++) list.Items.Add("Job " + n);
        var run = new Button { Text = "Run job", Left = 20, Top = 296, Width = 100, Enabled = false };
        var clear = new Button { Text = "Clear all", Left = 140, Top = 296, Width = 100 };
        var status = Words("Choose a job.", 336);
        list.SelectedIndexChanged += (s, e) => { run.Enabled = list.SelectedItem != null; };
        run.Click += (s, e) => {
            var job = "" + list.SelectedItem;
            var ok = MessageBox.Show(form, "Run " + job + " now?", "Confirm job", MessageBoxButtons.YesNo);
            Log("confirm " + job + " " + ok);
            if (ok == DialogResult.Yes) { status.Text = "Ran " + job; Log("ran " + job); }
        };
        clear.Click += (s, e) => { list.Items.Clear(); Log("cleared"); };
        form.Controls.AddRange(new Control[] { list, run, clear, status });
    }
}
