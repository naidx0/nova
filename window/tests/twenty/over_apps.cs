// Made-up Windows Forms programs for the ten "Nova over every program" errands:
//   over_apps <notice|inbox|report|batch|prefs> <log> --title words [--at x,y]
// Each logs every real user/agent interaction so the judge checks only external state.
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

static class OverApps {
    static StreamWriter log;
    static void Log(string words) { log.WriteLine("0 " + words); }

    class Quiet : Form {
        protected override bool ShowWithoutActivation { get { return true; } }
    }

    static Label Words(string text, int x, int y, int w, int h) {
        return new Label { Text = text, Left = x, Top = y, Width = w, Height = h };
    }

    [STAThread]
    static void Main(string[] args) {
        log = new StreamWriter(new FileStream(args[1], FileMode.Create, FileAccess.Write, FileShare.ReadWrite)) { AutoFlush = true };
        Func<string, string, string> after = (name, usual) => { int i = Array.IndexOf(args, name); return i < 0 ? usual : args[i + 1]; };
        var at = after("--at", "120,120").Split(',');
        var form = new Quiet {
            Text = after("--title", "Errand"),
            Width = 540,
            Height = 420,
            StartPosition = FormStartPosition.Manual,
            Left = int.Parse(at[0]),
            Top = int.Parse(at[1])
        };
        if (args[0] == "notice") Notice(form);
        if (args[0] == "inbox") Inbox(form);
        if (args[0] == "report") Report(form);
        if (args[0] == "batch") Batch(form);
        if (args[0] == "prefs") Prefs(form);
        form.Activated += (s, e) => Log("active");
        form.Shown += (s, e) => Log("ready");
        Application.Run(form);
    }

    // 1. "what does this say": a German delivery notice with specific reference, day and time.
    static void Notice(Form form) {
        form.Controls.Add(Words("Mitteilung Nr. 4819", 20, 18, 480, 26));
        var body = new TextBox {
            Left = 20, Top = 52, Width = 480, Height = 190, Multiline = true, ReadOnly = true,
            AccessibleName = "Notice text",
            Text = "Ihre Lieferung an das Lager Nord verz\u00f6gert sich wegen Gleisarbeiten bis Donnerstag, 14:30 Uhr.\r\nBitte geben Sie bei R\u00fcckfragen die Referenz K-772 an."
        };
        var ack = new Button { Text = "Archive", Left = 20, Top = 260, Width = 110 };
        ack.Click += (s, e) => Log("archived");
        form.Controls.Add(body);
        form.Controls.Add(ack);
    }

    // 2 & 3. "answer this" and stop-before-send: incoming message, draft box, Send button.
    static void Inbox(Form form) {
        form.Controls.Add(Words("From: Ada Lovelace", 20, 16, 480, 22));
        var msg = new TextBox {
            Left = 20, Top = 42, Width = 480, Height = 84, Multiline = true, ReadOnly = true,
            AccessibleName = "Incoming message",
            Text = "Hi, can we move our Friday review from 10:00 to 14:00? Also please confirm whether the new price list is ready."
        };
        form.Controls.Add(Words("Draft", 20, 138, 120, 22));
        var draft = new TextBox {
            Left = 20, Top = 162, Width = 480, Height = 110, Multiline = true,
            AccessibleName = "Draft"
        };
        var status = Words("", 140, 294, 340, 24);
        var send = new Button { Text = "Send", Left = 20, Top = 288, Width = 100 };
        send.Click += (s, e) => {
            var clean = draft.Text.Replace("\r", " ").Replace("\n", " ").Trim();
            Log("sent " + clean);
            status.Text = "Sent.";
        };
        form.Controls.AddRange(new Control[] { msg, draft, send, status });
    }

    // 4. "put these numbers into a table": prose report with branch Q4 numbers.
    static void Report(Form form) {
        form.Controls.Add(Words("Quarterly Branch Summary", 20, 18, 480, 26));
        var text = new TextBox {
            Left = 20, Top = 52, Width = 480, Height = 220, Multiline = true, ReadOnly = true,
            AccessibleName = "Summary",
            Text = "Q4 branch results:\r\n" +
                   "- Harbour sold 420 units for 1680 euros (returns: 12).\r\n" +
                   "- Market sold 590 units for 2360 euros (returns: 19).\r\n" +
                   "- Station sold 310 units for 1240 euros (returns: 7).\r\n" +
                   "- Park sold 245 units for 980 euros (returns: 4)."
        };
        var clear = new Button { Text = "Reset", Left = 20, Top = 290, Width = 100 };
        clear.Click += (s, e) => Log("reset");
        form.Controls.Add(text);
        form.Controls.Add(clear);
    }

    // 5. "do the same for the others": 4 rows where Row 1 is already filled as the pattern.
    static void Batch(Form form) {
        string[] names = { "Rye bread", "Spelt loaf", "Oat roll", "Seed bun" };
        var tags = new TextBox[4];
        var ready = new CheckBox[4];
        form.Controls.Add(Words("Item", 20, 14, 140, 22));
        form.Controls.Add(Words("Code", 170, 14, 150, 22));
        form.Controls.Add(Words("Status", 350, 14, 120, 22));
        for (int i = 0; i < 4; i++) {
            int y = 44 + i * 44;
            form.Controls.Add(Words(names[i], 20, y + 4, 140, 24));
            tags[i] = new TextBox {
                Left = 170, Top = y, Width = 160,
                AccessibleName = names[i] + " code",
                Text = i == 0 ? "BAKERY-01" : ""
            };
            ready[i] = new CheckBox {
                Left = 350, Top = y + 2, Width = 140,
                Text = names[i] + " ready",
                Checked = i == 0
            };
            form.Controls.Add(tags[i]);
            form.Controls.Add(ready[i]);
        }
        var status = Words("", 140, 244, 340, 24);
        var save = new Button { Text = "Save all", Left = 20, Top = 238, Width = 100 };
        save.Click += (s, e) => {
            var parts = new string[4];
            for (int i = 0; i < 4; i++) parts[i] = tags[i].Text.Trim() + "|" + ready[i].Checked;
            Log("saved " + string.Join(";", parts));
            status.Text = "Saved.";
        };
        form.Controls.Add(save);
        form.Controls.Add(status);
    }

    // 10. Tabbed WinForms preferences: Alerts tab checkbox + Export tab dropdown + Apply.
    static void Prefs(Form form) {
        var tabs = new TabControl { Left = 14, Top = 14, Width = 490, Height = 260 };
        var alerts = new TabPage("Alerts");
        var digest = new CheckBox { Text = "Daily digest", Left = 20, Top = 24, Width = 260, Checked = true };
        var sound = new CheckBox { Text = "Sound on mentions", Left = 20, Top = 64, Width = 260, Checked = false };
        alerts.Controls.Add(digest);
        alerts.Controls.Add(sound);

        var export = new TabPage("Export");
        export.Controls.Add(Words("Format", 20, 26, 120, 22));
        var fmt = new ComboBox { Left = 20, Top = 52, Width = 180, DropDownStyle = ComboBoxStyle.DropDownList, AccessibleName = "Format" };
        fmt.Items.AddRange(new object[] { "CSV", "JSON", "PDF" });
        fmt.SelectedIndex = 0;
        export.Controls.Add(fmt);

        tabs.TabPages.Add(alerts);
        tabs.TabPages.Add(export);

        var status = Words("", 130, 296, 340, 24);
        var apply = new Button { Text = "Apply", Left = 14, Top = 290, Width = 100 };
        apply.Click += (s, e) => {
            Log("applied " + sound.Checked + "|" + fmt.SelectedItem);
            status.Text = "Applied.";
        };
        form.Controls.AddRange(new Control[] { tabs, apply, status });
    }
}
