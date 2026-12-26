// Build-time renderer for the smooth Vietnamese text on the 240px GC9A01.
// csc /out:.build/render-font.exe render-font.cs
// .build/render-font.exe assets/font.dat
//
// u8 face count, then per face: u16 glyph count, u8 line height, u8 0, u32 table offset.
// Glyph (12 bytes, sorted): u16 code, u8 width, u8 height, i8 left, u8 top, u8 advance, u8 0, u32 offset of its coverage.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Linq;
class RenderFont {
    const int S = 6;
    const string Digits = "0123456789-";
    const string Distance = "0123456789-, km";
    const string Vietnamese = "ÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴĐ";
    static void Main(string[] args) {
        string all = new string(Enumerable.Range(32, 95).Select(i => (char)i).ToArray())
            + Vietnamese + Vietnamese.ToLowerInvariant() + "·…";
        var faces = new[] {
            Tuple.Create(13f, all), Tuple.Create(17f, all),
            Tuple.Create(27f, Distance), Tuple.Create(42f, Distance), Tuple.Create(84f, Digits)
        };
        var tables = new MemoryStream(); var pixels = new MemoryStream(); var head = new MemoryStream();
        var h = new BinaryWriter(head); var t = new BinaryWriter(tables); var p = new BinaryWriter(pixels);
        int tablesAt = 1 + faces.Length * 8;
        int pixelsAt = tablesAt + faces.Sum(f => f.Item2.Distinct().Count()) * 12;
        h.Write((byte)faces.Length);
        var family = new FontFamily("Arial");
        foreach (var face in faces) {
            float em = face.Item1;
            float ascent = em * family.GetCellAscent(FontStyle.Bold) / family.GetEmHeight(FontStyle.Bold);
            int line = (int)Math.Ceiling(ascent + em * family.GetCellDescent(FontStyle.Bold) / family.GetEmHeight(FontStyle.Bold));
            var glyphs = face.Item2.Distinct().OrderBy(c => c).ToArray();
            h.Write((ushort)glyphs.Length); h.Write((byte)line); h.Write((byte)0); h.Write(tablesAt + (int)tables.Length);
            foreach (char c in glyphs) Glyph(t, p, family, em, c, pixelsAt);
        }
        using (var file = File.Create(args[0])) { head.WriteTo(file); tables.WriteTo(file); pixels.WriteTo(file); }
    }
    static void Glyph(BinaryWriter t, BinaryWriter p, FontFamily family, float em, char c, int pixelsAt) {
        float advance;
        using (var bmp = new Bitmap(1, 1)) using (var g = Graphics.FromImage(bmp))
        using (var font = new Font(family, em * 10, FontStyle.Bold, GraphicsUnit.Pixel)) {
            var format = new StringFormat(StringFormat.GenericTypographic);
            format.FormatFlags |= StringFormatFlags.MeasureTrailingSpaces;
            advance = g.MeasureString(c.ToString(), font, 10000, format).Width / 10;
        }
        int left = 0, top = 0, width = 0, height = 0;
        byte[] cover = new byte[0];
        using (var path = new GraphicsPath()) {
            path.AddString(c.ToString(), family, (int)FontStyle.Bold, em, new PointF(0, 0), StringFormat.GenericTypographic);
            var box = path.GetBounds();
            if (box.Width > 0) {
                left = (int)Math.Floor(box.Left); top = Math.Max(0, (int)Math.Floor(box.Top));
                width = (int)Math.Ceiling(box.Right) - left; height = (int)Math.Ceiling(box.Bottom) - top;
                cover = new byte[width * height];
                using (var bmp = new Bitmap(width * S, height * S)) {
                    using (var g = Graphics.FromImage(bmp)) {
                        g.ScaleTransform(S, S); g.TranslateTransform(-left, -top); g.FillPath(Brushes.White, path);
                    }
                    for (int y = 0; y < height; y++) for (int x = 0; x < width; x++) {
                        int a = 0;
                        for (int j = 0; j < S; j++) for (int i = 0; i < S; i++) a += bmp.GetPixel(x * S + i, y * S + j).A;
                        cover[y * width + x] = (byte)((a + S * S / 2) / (S * S));
                    }
                }
            }
        }
        t.Write((ushort)c); t.Write((byte)width); t.Write((byte)height); t.Write((sbyte)left); t.Write((byte)top);
        t.Write((byte)Math.Round(advance)); t.Write((byte)0); t.Write(pixelsAt + (int)p.BaseStream.Length);
        p.Write(cover);
    }
}
