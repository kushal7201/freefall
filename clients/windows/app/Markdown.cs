// Answers: headings, lists, bold, italics and code of Markdown as a document
// that can be selected. Links stay text: nothing a model wrote can be clicked.

using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Documents;

namespace Freefall.App
{
    static class Markdown
    {
        internal enum Kind { Paragraph, Heading, Bullet, Number, Code, Rule }

        internal sealed class Block
        {
            public Kind Kind;
            public int Level;     // heading 1 to 3, list depth 0 to 3
            public string Text;
            public string Mark;   // "3." of a numbered line
        }

        internal sealed class Piece
        {
            public string Text;
            public bool Bold, Italic, Code;
        }

        // ---- reading ----

        internal static List<Block> Blocks(string text)
        {
            List<Block> found = new List<Block>();
            Block open = null;
            bool code = false;
            foreach (string raw in (text ?? "").Replace("\r", "").Split('\n'))
            {
                string line = raw.TrimEnd();
                string t = line.TrimStart();
                if (t.StartsWith("```") || t.StartsWith("~~~"))
                {
                    code = !code;
                    open = code ? Add(found, Kind.Code, 0, "") : null;
                    continue;
                }
                if (code)
                {
                    open.Text += (open.Text.Length > 0 ? "\n" : "") + line;
                    continue;
                }
                if (t.Length == 0) { open = null; continue; }
                int hashes = 0;
                while (hashes < t.Length && t[hashes] == '#') hashes++;
                if (hashes > 0 && hashes <= 6 && hashes < t.Length && t[hashes] == ' ')
                {
                    Add(found, Kind.Heading, Math.Min(3, hashes), t.Substring(hashes).Trim().TrimEnd('#').Trim());
                    open = null;
                    continue;
                }
                if (t.Length >= 3 && (t.Trim('-').Length == 0 || t.Trim('*').Length == 0 || t.Trim('_').Length == 0))
                {
                    Add(found, Kind.Rule, 0, "");
                    open = null;
                    continue;
                }
                int depth = Math.Min(3, (line.Length - t.Length) / 2);
                if (t.Length > 1 && (t[0] == '-' || t[0] == '*' || t[0] == '+' || t[0] == '\u2022') && t[1] == ' ')
                {
                    open = Add(found, Kind.Bullet, depth, t.Substring(2).Trim());
                    continue;
                }
                int digits = 0;
                while (digits < t.Length && digits < 4 && char.IsDigit(t[digits])) digits++;
                if (digits > 0 && digits + 1 < t.Length && (t[digits] == '.' || t[digits] == ')') && t[digits + 1] == ' ')
                {
                    open = Add(found, Kind.Number, depth, t.Substring(digits + 2).Trim());
                    open.Mark = t.Substring(0, digits) + ".";
                    continue;
                }
                if (t.StartsWith("> ")) t = t.Substring(2);
                if (open != null && open.Kind != Kind.Code) open.Text += (open.Kind == Kind.Paragraph ? "\n" : " ") + t;
                else open = Add(found, Kind.Paragraph, 0, t);
            }
            return found;
        }

        static Block Add(List<Block> to, Kind kind, int level, string text)
        {
            Block b = new Block();
            b.Kind = kind;
            b.Level = level;
            b.Text = text;
            to.Add(b);
            return b;
        }

        internal static List<Piece> Pieces(string text)
        {
            List<Piece> found = new List<Piece>();
            System.Text.StringBuilder run = new System.Text.StringBuilder();
            bool bold = false, italic = false;
            for (int i = 0; i < text.Length; i++)
            {
                char c = text[i];
                if (c == '\\' && i + 1 < text.Length && "\\`*_[]#".IndexOf(text[i + 1]) >= 0) { run.Append(text[++i]); continue; }
                if (c == '`')
                {
                    int end = text.IndexOf('`', i + 1);
                    if (end > i)
                    {
                        Cut(found, run, bold, italic);
                        Piece p = new Piece();
                        p.Text = text.Substring(i + 1, end - i - 1);
                        p.Code = true;
                        found.Add(p);
                        i = end;
                        continue;
                    }
                }
                if ((c == '*' || c == '_') && i + 1 < text.Length && text[i + 1] == c && (bold || text.IndexOf(new string(c, 2), i + 2, StringComparison.Ordinal) > 0))
                {
                    Cut(found, run, bold, italic);
                    bold = !bold;
                    i++;
                    continue;
                }
                if (c == '*' && (italic || Opens(text, i)))
                {
                    Cut(found, run, bold, italic);
                    italic = !italic;
                    continue;
                }
                run.Append(c);
            }
            Cut(found, run, bold, italic);
            return found;
        }

        // "*word*" is italics; "2 * 3" is not.
        static bool Opens(string text, int at)
        {
            return at + 1 < text.Length && text[at + 1] != '*' && !char.IsWhiteSpace(text[at + 1]) && (at == 0 || !char.IsLetterOrDigit(text[at - 1]))
                && text.IndexOf('*', at + 1) > 0;
        }

        static void Cut(List<Piece> to, System.Text.StringBuilder run, bool bold, bool italic)
        {
            if (run.Length == 0) return;
            Piece p = new Piece();
            p.Text = run.ToString();
            p.Bold = bold;
            p.Italic = italic;
            to.Add(p);
            run.Length = 0;
        }

        // ---- showing ----

        public static FlowDocument Document(string text)
        {
            FlowDocument d = new FlowDocument();
            d.PagePadding = new Thickness(0);
            d.FontFamily = Theme.Sans;
            d.FontSize = Theme.Body;
            d.TextAlignment = TextAlignment.Left;
            d.IsOptimalParagraphEnabled = d.IsHyphenationEnabled = false;
            bool first = true, listed = false;
            foreach (Block b in Blocks(text))
            {
                Paragraph p = new Paragraph();
                double above = first ? 0 : 7;
                switch (b.Kind)
                {
                    case Kind.Heading:
                        p.FontSize = b.Level == 1 ? 16 : b.Level == 2 ? 14.5 : 13;
                        p.FontWeight = FontWeights.SemiBold;
                        above = first ? 0 : 11;
                        Inline(p, b.Text);
                        break;
                    case Kind.Bullet:
                    case Kind.Number:
                        double left = 17 + 15 * b.Level + (b.Kind == Kind.Number && b.Mark.Length > 2 ? 6 : 0);
                        p.Margin = new Thickness(left, first ? 0 : listed ? 3 : 6, 0, 0);
                        p.TextIndent = -15 - (b.Kind == Kind.Number && b.Mark.Length > 2 ? 6 : 0);
                        Run mark = new Run(b.Kind == Kind.Bullet ? "\u2022" : b.Mark);
                        mark.SetResourceReference(TextElement.ForegroundProperty, b.Kind == Kind.Bullet ? "Accent" : "Ink2");
                        p.Inlines.Add(mark);
                        p.Inlines.Add(new Run(b.Kind == Kind.Bullet ? "\u2002\u200A" : "\u2009"));
                        Inline(p, b.Text);
                        break;
                    case Kind.Code:
                        p.FontFamily = Theme.Mono;
                        p.FontSize = 12;
                        p.Padding = new Thickness(9, 7, 9, 7);
                        p.SetResourceReference(Block2.BackgroundProperty, "Raised");
                        p.Inlines.Add(new Run(b.Text));
                        break;
                    case Kind.Rule:
                        p.BorderThickness = new Thickness(0, 0, 0, 1);
                        p.SetResourceReference(Block2.BorderBrushProperty, "HairlineStrong");
                        p.FontSize = 2;
                        break;
                    default:
                        Inline(p, b.Text);
                        break;
                }
                if (b.Kind != Kind.Bullet && b.Kind != Kind.Number) p.Margin = new Thickness(0, above, 0, 0);
                d.Blocks.Add(p);
                first = false;
                listed = b.Kind == Kind.Bullet || b.Kind == Kind.Number;
            }
            return d;
        }

        static void Inline(Paragraph to, string text)
        {
            foreach (Piece piece in Pieces(text))
            {
                string[] lines = piece.Text.Split('\n');
                for (int i = 0; i < lines.Length; i++)
                {
                    if (i > 0) to.Inlines.Add(new LineBreak());
                    if (lines[i].Length == 0) continue;
                    Run r = new Run(lines[i]);
                    if (piece.Bold) r.FontWeight = FontWeights.SemiBold;
                    if (piece.Italic) r.FontStyle = FontStyles.Italic;
                    if (piece.Code)
                    {
                        r.FontFamily = Theme.Mono;
                        r.FontSize = 12;
                        r.SetResourceReference(TextElement.BackgroundProperty, "Raised");
                    }
                    to.Inlines.Add(r);
                }
            }
        }

        // `Block` is this file's own class; WPF's is reached through here.
        static class Block2
        {
            public static readonly DependencyProperty BackgroundProperty = TextElement.BackgroundProperty;
            public static readonly DependencyProperty BorderBrushProperty = System.Windows.Documents.Block.BorderBrushProperty;
        }
    }
}
