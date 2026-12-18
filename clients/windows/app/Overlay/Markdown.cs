// Answers as a document that can be read, scrolled and selected: headings,
// bold, italics, code, lists, quotes, tables and rules of Markdown.
//
// A model wrote the text, so it is data and nothing more: no HTML, no
// pictures, no network, and nothing to click. A link shows its words and the
// address next to them. The scanner reads the text once from left to right
// (no regular expressions, no recursion worth the name), so there is no input
// that makes it slow, and what it does not understand is shown as written.

using System;
using System.Collections.Generic;
using System.Text;
using System.Windows;
using System.Windows.Documents;
using System.Windows.Media;
using Freefall.OnScreen;

namespace Freefall
{
    public static class Markdown
    {
        /// <summary>Characters shown at most. An answer from the brain has up to 4000.</summary>
        public const int Longest = 12000;
        const int MostBlocks = 400, MostRuns = 1500, MostColumns = 8, MostRows = 60;

        /// <summary>
        /// The text as a document in the theme in use (Palette). Safe on any
        /// input. Show it in anything that shows a FlowDocument.
        /// </summary>
        public static FlowDocument Render(string text, double fontSize)
        {
            double size = fontSize >= 8 && fontSize <= 48 ? fontSize : 13;
            FlowDocument d = New(size);
            string clean = Words.Clean(text, true, Longest);
            try { new Writer(d, size).Write(Read(clean)); }
            catch (Exception e)
            {
                Env.Report("markdown", e);
                d = New(size); // the plain text is still an answer
                d.Blocks.Add(new Paragraph(new Run(clean)));
            }
            return d;
        }

        static FlowDocument New(double size)
        {
            FlowDocument d = new FlowDocument();
            d.PagePadding = new Thickness(0);
            d.FontFamily = Words.Ui;
            d.FontSize = size;
            d.Foreground = Tint.Of(Palette.Ink);
            d.TextAlignment = TextAlignment.Left;
            d.IsOptimalParagraphEnabled = false;
            d.IsHyphenationEnabled = false;
            return d;
        }

        // ---- blocks ----

        internal enum Kind { Text, Heading, Item, Code, Quote, Table, Rule }

        internal sealed class Block
        {
            public Kind Kind;
            /// <summary>Heading 1 to 6, depth of an item from 0.</summary>
            public int Level;
            /// <summary>An item's number; below 0 for a bullet.</summary>
            public int Number = -1;
            /// <summary>Belongs to the list item before it.</summary>
            public bool Inside;
            public string Text = "";
            public List<string[]> Rows;
        }

        internal static List<Block> Read(string text)
        {
            List<Block> found = new List<Block>();
            string[] lines = text.Split('\n');
            List<int> indents = new List<int>(); // of the list items that are open
            Block open = null;
            StringBuilder more = new StringBuilder();
            for (int i = 0; i < lines.Length; i++)
            {
                string line = lines[i].TrimEnd(), t = line.TrimStart();
                int indent = line.Length - t.Length;
                if (found.Count >= MostBlocks)
                {
                    // Enough structure. The rest as one text.
                    Finish(ref open, more);
                    Block rest = new Block();
                    rest.Text = string.Join("\n", lines, i, lines.Length - i);
                    found.Add(rest);
                    return found;
                }
                if (t.Length == 0)
                {
                    Finish(ref open, more);
                    continue;
                }
                bool inside = indents.Count > 0 && indent >= indents[indents.Count - 1] + 2;

                int fence = Run(t, 0);
                if (fence >= 3 && (t[0] == '`' && t.IndexOf('`', fence) < 0 || t[0] == '~'))
                {
                    Finish(ref open, more);
                    Block code = Add(found, Kind.Code, inside);
                    bool first = true;
                    for (i++; i < lines.Length; i++)
                    {
                        string c = lines[i], ct = c.Trim();
                        if (ct.Length >= fence && ct[0] == t[0] && Run(ct, 0) == ct.Length) break;
                        if (!first) more.Append('\n');
                        first = false;
                        int drop = 0;
                        while (drop < indent && drop < c.Length && c[drop] == ' ') drop++;
                        more.Append(c, drop, c.Length - drop);
                    }
                    code.Text = more.ToString();
                    more.Length = 0;
                    if (!inside) indents.Clear();
                    continue;
                }

                int hashes = t[0] == '#' ? Run(t, 0) : 0;
                if (hashes >= 1 && hashes <= 6 && hashes < t.Length && t[hashes] == ' ')
                {
                    Finish(ref open, more);
                    indents.Clear();
                    Block h = Add(found, Kind.Heading, false);
                    h.Level = hashes;
                    h.Text = t.Substring(hashes).Trim().TrimEnd('#').TrimEnd();
                    continue;
                }

                if (IsRule(t))
                {
                    Finish(ref open, more);
                    indents.Clear();
                    Add(found, Kind.Rule, false);
                    continue;
                }

                int number, after;
                if (IsItem(t, out number, out after))
                {
                    Finish(ref open, more);
                    while (indents.Count > 0 && indents[indents.Count - 1] > indent) indents.RemoveAt(indents.Count - 1);
                    if (indents.Count == 0 || indents[indents.Count - 1] < indent) indents.Add(indent);
                    open = Add(found, Kind.Item, false);
                    open.Level = Math.Min(4, indents.Count - 1);
                    open.Number = number;
                    string said = t.Substring(after).Trim();
                    if (said.StartsWith("[ ] ", StringComparison.Ordinal)) said = "\u2610 " + said.Substring(4);
                    else if (said.StartsWith("[x] ", StringComparison.OrdinalIgnoreCase)) said = "\u2611 " + said.Substring(4);
                    more.Append(said);
                    continue;
                }

                if (t[0] == '>')
                {
                    string said = t.TrimStart('>', ' ');
                    if (open == null || open.Kind != Kind.Quote)
                    {
                        Finish(ref open, more);
                        open = Add(found, Kind.Quote, inside);
                    }
                    else more.Append('\n');
                    more.Append(said);
                    if (!inside) indents.Clear();
                    continue;
                }

                if (t.IndexOf('|') >= 0 && i + 1 < lines.Length && IsTableLine(lines[i + 1]))
                {
                    Finish(ref open, more);
                    if (!inside) indents.Clear();
                    Block table = Add(found, Kind.Table, inside);
                    table.Rows = new List<string[]>();
                    table.Rows.Add(Cells(t));
                    for (i += 2; i < lines.Length && lines[i].IndexOf('|') >= 0; i++)
                        if (table.Rows.Count < MostRows) table.Rows.Add(Cells(lines[i].Trim()));
                    i--;
                    continue;
                }

                if (open != null)
                {
                    more.Append(open.Kind == Kind.Item ? ' ' : '\n').Append(t);
                    continue;
                }
                if (!inside) indents.Clear();
                open = Add(found, Kind.Text, inside);
                more.Append(t);
            }
            Finish(ref open, more);
            return found;
        }

        static Block Add(List<Block> to, Kind kind, bool inside)
        {
            Block b = new Block();
            b.Kind = kind;
            b.Inside = inside;
            to.Add(b);
            return b;
        }

        static void Finish(ref Block open, StringBuilder more)
        {
            if (open != null) open.Text = more.ToString();
            open = null;
            more.Length = 0;
        }

        /// <summary>How often the character at `at` repeats from there.</summary>
        static int Run(string s, int at)
        {
            int n = at;
            while (n < s.Length && s[n] == s[at]) n++;
            return n - at;
        }

        static bool IsRule(string t)
        {
            char c = t[0];
            if (c != '-' && c != '*' && c != '_') return false;
            int n = 0;
            foreach (char o in t)
            {
                if (o == c) n++;
                else if (o != ' ') return false;
            }
            return n >= 3;
        }

        static bool IsItem(string t, out int number, out int after)
        {
            number = -1;
            after = 0;
            if ("-*+\u2022".IndexOf(t[0]) >= 0)
            {
                after = 2;
                return t.Length > 1 && t[1] == ' ';
            }
            int n = 0;
            while (n < t.Length && n < 6 && t[n] >= '0' && t[n] <= '9') n++;
            if (n == 0 || n > 5 || n + 1 >= t.Length || t[n] != '.' && t[n] != ')' || t[n + 1] != ' ') return false;
            number = int.Parse(t.Substring(0, n), System.Globalization.CultureInfo.InvariantCulture);
            after = n + 2;
            return true;
        }

        /// <summary>The line under a table's head: |---|:--:|</summary>
        static bool IsTableLine(string line)
        {
            int dashes = 0, bars = 0;
            foreach (char c in line)
            {
                if (c == '-') dashes++;
                else if (c == '|') bars++;
                else if (c != ':' && c != ' ') return false;
            }
            return dashes >= 2 && bars >= 1;
        }

        static string[] Cells(string line)
        {
            if (line.StartsWith("|", StringComparison.Ordinal)) line = line.Substring(1);
            if (line.EndsWith("|", StringComparison.Ordinal) && !line.EndsWith("\\|", StringComparison.Ordinal)) line = line.Substring(0, line.Length - 1);
            List<string> cells = new List<string>();
            StringBuilder cell = new StringBuilder();
            for (int i = 0; i < line.Length; i++)
            {
                if (line[i] == '\\' && i + 1 < line.Length && line[i + 1] == '|') { cell.Append('|'); i++; }
                else if (line[i] == '|' && cells.Count < MostColumns - 1)
                {
                    cells.Add(cell.ToString().Trim());
                    cell.Length = 0;
                }
                else cell.Append(line[i]);
            }
            cells.Add(cell.ToString().Trim());
            return cells.ToArray();
        }

        // ---- words ----

        /// <summary>A piece of text in one style.</summary>
        internal struct Bit
        {
            public string Text;
            public bool Bold, Italic, Strike, Code, Quiet;

            public bool Like(Bit o)
            {
                return Bold == o.Bold && Italic == o.Italic && Strike == o.Strike && Code == o.Code && Quiet == o.Quiet;
            }
        }

        sealed class Token
        {
            public string Text;
            public char Mark; // 0 for text
            public int Count;
            public bool Opens, Closes, Paired, Starts;
            public Bit Style;
        }

        internal static List<Bit> Bits(string s)
        {
            List<Token> tokens = new List<Token>();
            Cut(s, tokens, 0);
            Pair(tokens);
            List<Bit> found = new List<Bit>();
            int bold = 0, italic = 0, strike = 0;
            foreach (Token t in tokens)
            {
                if (t.Mark != 0 && t.Paired)
                {
                    int step = t.Starts ? 1 : -1;
                    if (t.Mark == '~') strike += step;
                    else if (t.Count == 2) bold += step;
                    else italic += step;
                    continue;
                }
                Bit b = t.Style;
                b.Text = t.Text;
                b.Bold |= bold > 0;
                b.Italic |= italic > 0;
                b.Strike |= strike > 0;
                int last = found.Count - 1;
                if (last >= 0 && found[last].Like(b))
                {
                    b.Text = null;
                    Bit joined = found[last];
                    joined.Text += t.Text;
                    found[last] = joined;
                }
                else if (b.Text.Length > 0) found.Add(b);
            }
            return found;
        }

        // Plain text, code, links and the marks around bold, italics and strikes.
        static void Cut(string s, List<Token> to, int depth)
        {
            StringBuilder plain = new StringBuilder();
            HashSet<int> unclosed = new HashSet<int>(); // lengths of ` runs known to have no end
            for (int i = 0; i < s.Length; )
            {
                char c = s[i];
                if (c == '\\' && i + 1 < s.Length && IsPunctuation(s[i + 1]))
                {
                    plain.Append(s[i + 1]);
                    i += 2;
                    continue;
                }
                if (c == '`')
                {
                    int n = Run(s, i), end = unclosed.Contains(n) ? -1 : EndOfCode(s, i + n, n);
                    if (end < 0)
                    {
                        unclosed.Add(n);
                        plain.Append('`', n);
                        i += n;
                        continue;
                    }
                    Flush(plain, to);
                    Token code = new Token();
                    string inner = s.Substring(i + n, end - i - n).Replace('\n', ' ');
                    if (inner.Length > 2 && inner[0] == ' ' && inner[inner.Length - 1] == ' ') inner = inner.Substring(1, inner.Length - 2);
                    code.Text = inner;
                    code.Style.Code = true;
                    to.Add(code);
                    i = end + n;
                    continue;
                }
                bool picture = c == '!' && i + 1 < s.Length && s[i + 1] == '[';
                if (picture || c == '[')
                {
                    string words, address;
                    int after = Link(s, picture ? i + 1 : i, out words, out address);
                    if (after > 0)
                    {
                        Flush(plain, to);
                        if (words.Length == 0 && picture) words = "(picture)";
                        if (depth < 2) Cut(words, to, depth + 1);
                        else plain.Append(words);
                        if (address.Length > 0 && !picture && address != words)
                        {
                            Flush(plain, to);
                            Token where = new Token();
                            where.Text = (words.Length > 0 ? " (" : "(") + (address.Length > 300 ? address.Substring(0, 300) + "\u2026" : address) + ")";
                            where.Style.Quiet = true;
                            to.Add(where);
                        }
                        i = after;
                        continue;
                    }
                }
                if (c == '<')
                {
                    int end = s.IndexOf('>', i, Math.Min(300, s.Length - i));
                    if (end > i + 3 && IsAddress(s, i + 1, end))
                    {
                        plain.Append(s, i + 1, end - i - 1);
                        i = end + 1;
                        continue;
                    }
                }
                if (c == '*' || c == '_' || c == '~')
                {
                    int n = Run(s, i);
                    if (c == '~' ? n == 2 : n <= 3)
                    {
                        Flush(plain, to);
                        Marks(s, i, n, to);
                    }
                    else plain.Append(c, n);
                    i += n;
                    continue;
                }
                plain.Append(c);
                i++;
            }
            Flush(plain, to);
        }

        static void Flush(StringBuilder plain, List<Token> to)
        {
            if (plain.Length == 0) return;
            Token t = new Token();
            t.Text = plain.ToString();
            to.Add(t);
            plain.Length = 0;
        }

        static int EndOfCode(string s, int from, int length)
        {
            for (int j = from; j < s.Length && (j = s.IndexOf('`', j)) >= 0; )
            {
                int n = Run(s, j);
                if (n == length) return j;
                j += n;
            }
            return -1;
        }

        // "word *word* word", but not "2 * 3" and not "snake_case_name".
        static void Marks(string s, int at, int n, List<Token> to)
        {
            char c = s[at], before = at == 0 ? ' ' : s[at - 1], after = at + n >= s.Length ? ' ' : s[at + n];
            bool left = !char.IsWhiteSpace(after) && (!IsPunctuation(after) || char.IsWhiteSpace(before) || IsPunctuation(before));
            bool right = !char.IsWhiteSpace(before) && (!IsPunctuation(before) || char.IsWhiteSpace(after) || IsPunctuation(after));
            bool opens = left, closes = right;
            if (c == '_')
            {
                opens = left && (!right || IsPunctuation(before));
                closes = right && (!left || IsPunctuation(after));
            }
            if (n < 3) { to.Add(Mark(c, n, opens, closes)); return; }
            // Three: bold around italics, so the inner one closes first.
            bool inner = closes && !opens;
            to.Add(Mark(c, inner ? 1 : 2, opens, closes));
            to.Add(Mark(c, inner ? 2 : 1, opens, closes));
        }

        static Token Mark(char c, int count, bool opens, bool closes)
        {
            Token t = new Token();
            t.Text = new string(c, count);
            t.Mark = c;
            t.Count = count;
            t.Opens = opens;
            t.Closes = closes;
            return t;
        }

        static void Pair(List<Token> tokens)
        {
            List<Token> open = new List<Token>();
            foreach (Token t in tokens)
            {
                if (t.Mark == 0) continue;
                if (t.Closes)
                {
                    int at = open.FindLastIndex(delegate(Token o) { return o.Mark == t.Mark && o.Count == t.Count; });
                    if (at >= 0)
                    {
                        open[at].Paired = open[at].Starts = t.Paired = true;
                        open.RemoveRange(at, open.Count - at); // what opened in between stays as written
                        continue;
                    }
                }
                if (!t.Opens) continue;
                if (open.Count >= 40) open.RemoveAt(0);
                open.Add(t);
            }
        }

        // "[words](address)" at `at`: where it ends, or 0 when it is not a link.
        static int Link(string s, int at, out string words, out string address)
        {
            words = address = "";
            int end = Matching(s, at, '[', ']', 800);
            if (end < 0 || end + 1 >= s.Length || s[end + 1] != '(') return 0;
            int close = Matching(s, end + 1, '(', ')', 2200);
            if (close < 0) return 0;
            words = s.Substring(at + 1, end - at - 1).Replace('\n', ' ').Trim();
            address = s.Substring(end + 2, close - end - 2).Trim();
            int space = address.IndexOfAny(new char[] { ' ', '\n' }); // a title in quotes follows
            if (space > 0) address = address.Substring(0, space);
            address = address.Trim('<', '>');
            return close + 1;
        }

        static int Matching(string s, int at, char open, char close, int far)
        {
            int depth = 0, end = Math.Min(s.Length, at + far);
            for (int i = at; i < end; i++)
            {
                if (s[i] == '\\') i++;
                else if (s[i] == open) depth++;
                else if (s[i] == close && --depth == 0) return i;
            }
            return -1;
        }

        static bool IsAddress(string s, int from, int to)
        {
            bool mark = false;
            for (int i = from; i < to; i++)
            {
                if (char.IsWhiteSpace(s[i]) || s[i] == '<') return false;
                if (s[i] == ':' || s[i] == '@') mark |= i > from;
            }
            return mark && char.IsLetter(s[from]);
        }

        static bool IsPunctuation(char c)
        {
            return c > ' ' && c < '\u007F' && !(c >= '0' && c <= '9') && !(c >= 'A' && c <= 'Z') && !(c >= 'a' && c <= 'z');
        }

        // ---- the document ----

        sealed class Writer
        {
            readonly FlowDocument doc;
            readonly double size;
            readonly Color accent = Tint.Readable(Palette.Canopy, Palette.Surface), quiet = Palette.Ink2;
            readonly List<List> lists = new List<List>();
            int runs;

            public Writer(FlowDocument doc, double size)
            {
                this.doc = doc;
                this.size = size;
            }

            public void Write(List<Block> blocks)
            {
                foreach (Block b in blocks)
                {
                    if (b.Kind == Kind.Item) { Item(b); continue; }
                    BlockCollection to = doc.Blocks;
                    if (b.Inside && lists.Count > 0) to = lists[lists.Count - 1].ListItems.LastListItem.Blocks;
                    else lists.Clear();
                    Put(b, to);
                }
            }

            void Put(Block b, BlockCollection to)
            {
                double above = to.Count == 0 ? 0 : size * 0.6;
                if (b.Kind == Kind.Table) { Table(b, to, above); return; }
                Paragraph p = new Paragraph();
                p.Margin = new Thickness(0, above, 0, 0);
                switch (b.Kind)
                {
                    case Kind.Heading:
                        p.FontSize = Math.Round(size * (b.Level == 1 ? 1.23 : b.Level == 2 ? 1.12 : 1.04), 1);
                        p.FontWeight = FontWeights.SemiBold;
                        if (to.Count > 0) p.Margin = new Thickness(0, size * 0.95, 0, 0);
                        Inline(p, b.Text);
                        break;
                    case Kind.Code:
                        p.FontFamily = Words.Mono;
                        p.FontSize = Math.Max(8, size * 0.9);
                        p.Background = Tint.Of(Palette.SurfaceSunken);
                        p.BorderBrush = Tint.Of(Palette.Hairline);
                        p.BorderThickness = new Thickness(1);
                        p.Padding = new Thickness(9, 6, 9, 7);
                        Lines(p.Inlines, b.Text, null);
                        break;
                    case Kind.Quote:
                        p.BorderBrush = Tint.Of(Palette.HairlineStrong);
                        p.BorderThickness = new Thickness(3, 0, 0, 0);
                        p.Padding = new Thickness(9, 1, 0, 1);
                        p.Foreground = Tint.Of(quiet);
                        Inline(p, b.Text);
                        break;
                    case Kind.Rule:
                        p.FontSize = 1;
                        p.BorderBrush = Tint.Of(Palette.HairlineStrong);
                        p.BorderThickness = new Thickness(0, 0, 0, 1);
                        break;
                    default:
                        Inline(p, b.Text);
                        break;
                }
                to.Add(p);
            }

            void Item(Block b)
            {
                int level = Math.Min(b.Level, lists.Count);
                if (lists.Count > level + 1) lists.RemoveRange(level + 1, lists.Count - level - 1);
                bool numbered = b.Number >= 0;
                List list = lists.Count > level ? lists[level] : null;
                if (list != null && numbered != (list.MarkerStyle == TextMarkerStyle.Decimal))
                {
                    lists.RemoveRange(level, lists.Count - level);
                    list = null;
                }
                if (list == null)
                {
                    list = new List();
                    list.MarkerStyle = numbered ? TextMarkerStyle.Decimal : level == 0 ? TextMarkerStyle.Disc : level == 1 ? TextMarkerStyle.Circle : TextMarkerStyle.Square;
                    list.Foreground = Tint.Of(accent); // the marks
                    if (numbered) list.StartIndex = Math.Max(1, b.Number);
                    list.Padding = new Thickness(size * (numbered ? b.Number > 99 ? 2.6 : 1.9 : 1.5), 0, 0, 0);
                    list.MarkerOffset = size * 0.45;
                    BlockCollection to = level == 0 ? doc.Blocks : lists[level - 1].ListItems.LastListItem.Blocks;
                    list.Margin = new Thickness(0, to.Count == 0 ? 0 : size * (level == 0 ? 0.6 : 0.3), 0, 0);
                    to.Add(list);
                    lists.Add(list);
                }
                Paragraph p = new Paragraph();
                p.Margin = new Thickness(0);
                p.Foreground = Tint.Of(Palette.Ink);
                Inline(p, b.Text);
                ListItem item = new ListItem(p);
                item.Foreground = Tint.Of(Palette.Ink);
                item.Margin = new Thickness(0, list.ListItems.Count == 0 ? 0 : size * 0.3, 0, 0);
                list.ListItems.Add(item);
            }

            void Table(Block b, BlockCollection to, double above)
            {
                int columns = 0;
                foreach (string[] row in b.Rows) columns = Math.Max(columns, row.Length);
                Table table = new Table();
                table.CellSpacing = 0;
                table.Margin = new Thickness(0, above, 0, 0);
                table.BorderBrush = Tint.Of(Palette.HairlineStrong);
                table.BorderThickness = new Thickness(0, 1, 0, 0);
                for (int i = 0; i < columns; i++) table.Columns.Add(new TableColumn());
                TableRowGroup group = new TableRowGroup();
                table.RowGroups.Add(group);
                for (int r = 0; r < b.Rows.Count; r++)
                {
                    TableRow row = new TableRow();
                    if (r == 0) row.FontWeight = FontWeights.SemiBold;
                    for (int c = 0; c < columns; c++)
                    {
                        Paragraph p = new Paragraph();
                        p.Margin = new Thickness(0);
                        Inline(p, c < b.Rows[r].Length ? b.Rows[r][c] : "");
                        TableCell cell = new TableCell(p);
                        cell.Padding = new Thickness(5, 3, 5, 3);
                        cell.BorderBrush = Tint.Of(r == 0 ? Palette.HairlineStrong : Palette.Hairline);
                        cell.BorderThickness = new Thickness(0, 0, 0, 1);
                        row.Cells.Add(cell);
                    }
                    group.Rows.Add(row);
                }
                to.Add(table);
            }

            void Inline(Paragraph p, string text)
            {
                if (Words.Reading(text) == FlowDirection.RightToLeft) p.FlowDirection = FlowDirection.RightToLeft;
                // Past the limit every word is still there, only plain.
                if (runs > MostRuns) { Lines(p.Inlines, text, null); return; }
                List<Bit> bits = Bits(text);
                if (bits.Count > MostRuns) { Lines(p.Inlines, text, null); runs = MostRuns + 1; return; }
                foreach (Bit b in bits) Lines(p.Inlines, b.Text, b);
            }

            void Lines(InlineCollection to, string text, Bit? style)
            {
                int from = 0;
                while (true)
                {
                    if (runs > MostRuns)
                    {
                        to.Add(new Run(text.Substring(from).Replace('\n', ' ')));
                        return;
                    }
                    int end = text.IndexOf('\n', from);
                    string line = end < 0 ? text.Substring(from) : text.Substring(from, end - from);
                    if (line.Length > 0)
                    {
                        Run run = new Run(line);
                        if (style.HasValue) Dress(run, style.Value);
                        to.Add(run);
                        runs++;
                    }
                    if (end < 0) return;
                    to.Add(new LineBreak());
                    runs++;
                    from = end + 1;
                }
            }

            void Dress(Run run, Bit b)
            {
                if (b.Bold) run.FontWeight = FontWeights.SemiBold;
                if (b.Italic) run.FontStyle = FontStyles.Italic;
                if (b.Strike) run.TextDecorations = TextDecorations.Strikethrough;
                if (b.Quiet) run.Foreground = Tint.Of(quiet);
                if (!b.Code) return;
                run.FontFamily = Words.Mono;
                run.FontSize = Math.Max(8, size * 0.92);
                run.Background = Tint.Of(Palette.Fade(Palette.Ink, Palette.Dark ? 0.12 : 0.08));
            }
        }
    }
}
