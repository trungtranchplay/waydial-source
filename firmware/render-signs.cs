// Every sign at 101 px; the ESP scales them down smoothly to the size a view needs.
// Build-time renderer for the 240px GC9A01. No floating-point rasterization on the ESP.
// csc /out:.build/render-signs.exe render-signs.cs
// .build/render-signs.exe assets/hud-signs.dat signs/sheet.png
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Drawing2D;
class HudSigns {
    const int S=8;
    static Brush Red=new SolidBrush(Color.FromArgb(255,0,0));
    static Brush Blue=new SolidBrush(Color.FromArgb(0,112,248));
    static Brush Gold=new SolidBrush(Color.FromArgb(248,204,0));
    static Brush White=Brushes.White, Black=Brushes.Black;
    static void Disc(Graphics g, Brush c, float r) { g.FillEllipse(c,-r,-r,2*r,2*r); }
    static void Line(Graphics g,Brush c,float w,params PointF[] pts) {
        using (var pen=new Pen(c,w)) {
            pen.StartCap=pen.EndCap=LineCap.Round; pen.LineJoin=LineJoin.Round;
            g.DrawLines(pen,pts);
        }
    }
    static PointF P(float x,float y) { return new PointF(x,y); }
    static void Box(Graphics g,Brush b,float x,float y,float w,float h,float r) {
        using (var p=new GraphicsPath()) {
            float a=r*2;
            p.AddArc(x,y,a,a,180,90); p.AddArc(x+w-a,y,a,a,270,90);
            p.AddArc(x+w-a,y+h-a,a,a,0,90); p.AddArc(x,y+h-a,a,a,90,90);
            p.CloseFigure(); g.FillPath(b,p);
        }
    }
    static void Car(Graphics g,Brush b,float x) {
        g.FillPolygon(b,new[]{P(x-3.6f,-0.5f),P(x-2.4f,-5),P(x+2.4f,-5),P(x+3.6f,-0.5f)});
        g.FillPolygon(White,new[]{P(x-2.3f,-0.9f),P(x-1.6f,-3.8f),P(x+1.6f,-3.8f),P(x+2.3f,-0.9f)});
        Box(g,b,x-4.4f,-0.9f,8.8f,5,1);
        g.FillRectangle(b,x-4,3.5f,2.2f,2.8f); g.FillRectangle(b,x+1.8f,3.5f,2.2f,2.8f);
        g.FillEllipse(White,x-3.4f,0.6f,1.8f,1.8f); g.FillEllipse(White,x+1.6f,0.6f,1.8f,1.8f);
    }
    static void Bend(Graphics g,int side,float x,float y) {
        // An arrow from (x,y) up and to a side.
        using(var pen=new Pen(Color.Black,2.6f)) {
            {
                pen.LineJoin=LineJoin.Round; g.DrawLines(pen,new[]{P(x,y),P(x,-4),P(x+side*4,-4)});
                float t=x+side*3.6f; g.FillPolygon(Black,new[]{P(t,-7.6f),P(t,-0.4f),P(t+side*5,-4)});
            }
        }
    }
    static void Up(Graphics g,float x) {
        Line(g,Black,2.6f,P(x,8.5f),P(x,-4)); g.FillPolygon(Black,new[]{P(x-3.8f,-4),P(x+3.8f,-4),P(x,-10)});
    }
    // Prohibitions: 14 cars, 15 motorcycles, 16 left and back, 17 right and back, 18 left and right,
    // 19 ahead and left, 20 ahead and right, 21 road closed, 22 any other.
    static void Ban(Graphics g,int id) {
        Disc(g,Red,16.5f); Disc(g,White,13);
        if(id==21) return;
        if(id==22) { Line(g,Black,3.4f,P(0,-7),P(0,2)); g.FillEllipse(Black,-1.9f,5.1f,3.8f,3.8f); return; }
        if(id==14) { var was=g.Save(); g.ScaleTransform(1.75f,1.75f); Car(g,Black,0); g.Restore(was); }
        if(id==15) {
            using(var pen=new Pen(Color.Black,1.7f)) { g.DrawEllipse(pen,-9.6f,0.6f,6.6f,6.6f); g.DrawEllipse(pen,3,0.6f,6.6f,6.6f); }
            Line(g,Black,2.4f,P(-6.3f,3.4f),P(-2.4f,0.6f),P(2.4f,0.8f),P(4.4f,-3.4f)); Line(g,Black,1.7f,P(4.2f,-3.6f),P(6.3f,3.6f));
            Line(g,Black,1.7f,P(2.6f,-4.6f),P(5,-4)); Line(g,Black,2.4f,P(-6.4f,-0.8f),P(-2,-0.8f)); Box(g,Black,-2.6f,0.4f,5,4.4f,1);
        }
        if(id==16) { Turns(g,-1); }
        if(id==17) { Turns(g,1); }
        if(id==18) { Bend(g,-1,0,8.5f); Bend(g,1,0,8.5f); }
        if(id==19) { Up(g,2.6f); Side(g,-1,2.6f); }
        if(id==20) { Up(g,-2.6f); Side(g,1,-2.6f); }
        Line(g,Red,2.4f,P(-9.6f,-9.6f),P(9.6f,9.6f));
    }
    static void Turns(Graphics g,int side) {
        float x=-side*5.4f;
        Line(g,Black,2.4f,P(x,8.6f),P(x,-6),P(x+side*6,-6)); g.FillPolygon(Black,new[]{P(x+side*6,-9.4f),P(x+side*6,-2.6f),P(x+side*11,-6)});
        Line(g,Black,2.4f,P(x,0.4f),P(x+side*7.4f,0.4f),P(x+side*7.4f,4)); g.FillPolygon(Black,new[]{P(x+side*7.4f-3.3f,3.6f),P(x+side*7.4f+3.3f,3.6f),P(x+side*7.4f,8.4f)});
    }
    static void Side(Graphics g,int side,float x) {
        Line(g,Black,2.6f,P(x,3),P(x+side*5,3)); float t=x+side*5; g.FillPolygon(Black,new[]{P(t,-0.4f),P(t,6.4f),P(t+side*5,3)});
    }
    // Yellow triangles: 10 railway, 11 works, 12 bump, 13 traffic light.
    static void Warning(Graphics g,int id) {
        var edge=new[]{P(0,-13),P(-14,11.5f),P(14,11.5f)};
        using(var pen=new Pen(Red,4.6f)) { pen.LineJoin=LineJoin.Round; g.DrawPolygon(pen,edge); }
        g.FillPolygon(Gold,new[]{P(0,-9.6f),P(-11.2f,9.9f),P(11.2f,9.9f)});
        if(id==10) {
            g.FillRectangle(Black,1.2f,-1.8f,5,7.2f); g.FillRectangle(Gold,2.5f,-0.4f,2.4f,2.4f);
            g.FillRectangle(Black,0.5f,-2.6f,6.2f,1.3f);
            Box(g,Black,-6.4f,1,8.4f,4.4f,1); g.FillRectangle(Black,-5.2f,-1.6f,1.8f,3.4f);
            g.FillPolygon(Black,new[]{P(-6.2f,5),P(-8,7.4f),P(-5,7.4f)});
            foreach(float x in new[]{-3.4f,0.4f,4.3f}) g.FillEllipse(Black,x-1.6f,4.6f,3.2f,3.2f);
        } else if(id==11) {
            g.FillEllipse(Black,-1.6f,-5.4f,2.9f,2.9f);
            Line(g,Black,2.4f,P(-0.8f,-1.4f),P(-2.8f,2.6f)); Line(g,Black,1.8f,P(-2.8f,2.6f),P(-0.8f,5),P(-1.6f,8));
            Line(g,Black,1.8f,P(-2.8f,2.6f),P(-5,5),P(-6.4f,8)); Line(g,Black,1.4f,P(-0.6f,-1.2f),P(1.8f,1.4f),P(2.6f,1.8f));
            Line(g,Black,1.1f,P(-0.8f,0.6f),P(5,5)); g.FillPolygon(Black,new[]{P(2.4f,8.8f),P(5.6f,4.6f),P(8.8f,8.8f)});
        } else if(id==12) {
            using(var p=new GraphicsPath()) {
                p.AddBezier(-8.4f,7,-6,7,-6,1,-3.7f,1); p.AddBezier(-3.7f,1,-1.6f,1,-1.6f,5.4f,0,5.4f);
                p.AddBezier(0,5.4f,1.6f,5.4f,1.6f,1,3.7f,1); p.AddBezier(3.7f,1,6,1,6,7,8.4f,7); p.CloseFigure(); g.FillPath(Black,p);
            }
        } else {
            Box(g,Black,-3.2f,-5.4f,6.4f,14.4f,1.6f);
            g.FillEllipse(Red,-1.9f,-4.4f,3.8f,3.8f); g.FillEllipse(Gold,-1.9f,-0.1f,3.8f,3.8f);
            using(var green=new SolidBrush(Color.FromArgb(0,200,80))) g.FillEllipse(green,-1.9f,4.2f,3.8f,3.8f);
        }
    }
    static void Icon(Graphics g,int id) {
        if(id==6) {
            Disc(g,Red,26.5f); Disc(g,White,22);
            Box(g,Black,-16,-8,32,20,3);
            g.FillPolygon(Black,new[]{P(-10,-7),P(-6,-13),P(6,-13),P(10,-7)});
            Box(g,White,9,-5,4,2,1);
            g.TranslateTransform(0,2); Disc(g,White,8); Disc(g,Black,5.8f);
            g.TranslateTransform(-2,-2); Disc(g,White,1.6f); return;
        }
        if(id>=14) { Ban(g,id); return; }
        if(id>=10) { Warning(g,id); return; }
        if(id>=7) {
            Disc(g,Red,16.5f); Disc(g,White,13);
            if(id==8) { Car(g,Red,-5.6f); Car(g,Black,5.6f); return; }
            if(id==7) {
                using(var pen=new Pen(Color.Black,3.2f)) {
                    g.DrawLine(pen,5,9,5,-2.5f); g.DrawArc(pen,-5,-7.5f,10,10,180,180); g.DrawLine(pen,-5,-2.6f,-5,3);
                }
                g.FillPolygon(Black,new[]{P(-9.6f,2.5f),P(-0.4f,2.5f),P(-5,9)});
            } else {
                Line(g,Black,3.4f,P(0,9),P(0,-3)); g.FillPolygon(Black,new[]{P(-5.5f,-2.5f),P(5.5f,-2.5f),P(0,-10.5f)});
            }
            Line(g,Red,2.6f,P(-9.6f,-9.6f),P(9.6f,9.6f)); return;
        }
        if(id==1) {
            Box(g,Blue,-16.5f,-16.5f,33,33,4);
            g.FillPolygon(White,new[]{P(0,-14.5f),P(-14,12),P(14,12)});
            g.FillEllipse(Black,-1,-7,3.7f,3.7f);
            Line(g,Black,2.4f,P(0,-2),P(-1,3));
            Line(g,Black,1.6f,P(-5,2),P(-1,-2),P(4,2));
            Line(g,Black,2,P(-5,7),P(-1,2),P(4,7));
            for(int x=-9;x<=9;x+=4)Line(g,Black,1.4f,P(x,9),P(x-1,10.5f));
            return;
        }
        Disc(g,Red,16.5f); Disc(g,(id==2||id==3)?Blue:id==0?Gold:White,13);
        if(id==0) {
            Line(g,Black,3.4f,P(0,-7),P(0,2));g.TranslateTransform(0,7);Disc(g,Black,1.9f);return;
        }
        if(id==4||id==5) {
            int t=id==4?-1:1;
            Line(g,Black,3.3f,P(-t*4,8),P(-t*4,-4),P(t*5,-4));
            g.FillPolygon(Black,new[]{P(t*10,-4),P(t*3,-10),P(t*3,2)});
        }
        Line(g,Red,3.4f,P(-10,-10),P(10,10));
        if(id==3) Line(g,Red,3.4f,P(-10,10),P(10,-10));
    }
    static void Draw(BinaryWriter w,int width,int height,Action<Graphics> render) {
        using (var bmp=new Bitmap(width*S,height*S)) {
            using (var g=Graphics.FromImage(bmp)) {
                g.ScaleTransform(S,S); g.TranslateTransform(width/2f,height/2f);
                render(g);
            }
            for(int y=0;y<height;y++) for(int x=0;x<width;x++) {
                int a=0,r=0,g=0,b=0;
                for(int j=0;j<S;j++)for(int i=0;i<S;i++) {
                    var c=bmp.GetPixel(x*S+i,y*S+j);
                    a+=c.A; r+=c.A*c.R; g+=c.A*c.G; b+=c.A*c.B;
                }
                w.Write((ushort)(a==0?0:((r/a>>3)<<11)|((g/a>>2)<<5)|(b/a>>3)));
                w.Write((byte)((a+S*S/2)/(S*S)));
            }
        }
    }
    static void Main(string[] args) {
        using(var sheet=new Bitmap(args[1])) using(var w=new BinaryWriter(File.Create(args[0]))) {
            for(int i=0;i<23;i++){
                if(i!=6&&i!=22) { Draw(w,101,101,g=>{
                    g.InterpolationMode=InterpolationMode.HighQualityBicubic; g.PixelOffsetMode=PixelOffsetMode.HighQuality;
                    g.DrawImage(sheet,new RectangleF(-50.5f,-50.5f,101,101),new RectangleF(i%8*404,i/8*404,404,404),GraphicsUnit.Pixel);
                }); continue; }
                float scale=101f/(i==6?53:33);
                Draw(w,101,101,g=>{ g.ScaleTransform(scale,scale); Icon(g,i); });
            }
        }
    }
}
