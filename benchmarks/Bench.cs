using System;
using System.IO;
using System.IO.Compression;
using System.Drawing;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Linq;
class Bench {
[DllImport("libvips-42.dll",CallingConvention=CallingConvention.Cdecl)] static extern int vips_init(string s);
[DllImport("libvips-42.dll",CallingConvention=CallingConvention.Cdecl)] static extern IntPtr vips_image_new_from_file(string p,IntPtr end);
[DllImport("libvips-42.dll",CallingConvention=CallingConvention.Cdecl)] static extern int vips_image_write_to_file(IntPtr im,string p,IntPtr end);
public static void Main(){
Directory.CreateDirectory("samples");
using(var b=new Bitmap(2400,3394))using(var g=Graphics.FromImage(b)){
g.Clear(Color.White);
var rand=new Random(42);
for(int i=0;i<1800;i++)g.FillRectangle(i%2==0?Brushes.DarkSlateBlue:Brushes.CadetBlue,rand.Next(2350),rand.Next(3370),rand.Next(120),rand.Next(140));
b.Save("samples/1.jpg",System.Drawing.Imaging.ImageFormat.Jpeg);
}
vips_init("bench");
var img=vips_image_new_from_file("samples/1.jpg",IntPtr.Zero);
foreach(var ext in new[]{"webp","avif","png","tif","gif"})Console.WriteLine(ext+" "+vips_image_write_to_file(img,"samples/1."+ext,IntPtr.Zero));
foreach(var ext in new[]{"jpg","webp","avif"}){
var zip="sample-"+ext+".zip";
if(!File.Exists(zip))using(var z=ZipFile.Open(zip,ZipArchiveMode.Create)){
for(int i=1;i<=24;i++)z.CreateEntryFromFile("samples/1."+ext,i+"."+ext,CompressionLevel.NoCompression);
}
for(int rep=0;rep<3;rep++){
var sw=Stopwatch.StartNew();var ep=Merger.ReadArchive(zip);
Console.WriteLine(ext+" list "+sw.Elapsed.TotalMilliseconds);
for(int i=0;i<12;i++){
if(i>0)sw.Restart();
using(var z=ZipFile.OpenRead(zip))using(var stream=z.Entries[ep.Pages[i].Index].Open())using(var im=ModernImage.Decode(stream,"."+ext)){}
Console.WriteLine(ext+" "+(i==0?"first":"next")+" "+sw.Elapsed.TotalMilliseconds);
}
}
}
Console.WriteLine("peak "+Process.GetCurrentProcess().PeakWorkingSet64);
}}
