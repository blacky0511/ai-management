using System;
using System.IO;
using System.IO.Compression;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;

namespace ScoutUpdate {
    internal sealed class Bundle : IDisposable {
        internal const string Release = "release-8E5AE1A0";
        internal const string Product = "password-product";
        internal const string Manifest = Product + ".sha256.json";
        internal const string BasePin = "B19359E600B2D5B1AE3EABB68F2434EF9430F4BDE1341D63E8213D5F6F5D9376";
        internal const string PayloadPin = "503EA418D9648CB873E8C4199A03218EDDFE4C1B28D918C7BEA59631192ECB12";
        internal readonly byte[] OldManifest, NewManifest;
        internal readonly Dictionary<string,string> Old, New, Platform;
        private readonly ZipArchive delta;
        internal readonly string NewPin;

        internal static void Require(bool ok, string reason) { if (!ok) throw new InvalidDataException(reason); }
        internal static string Hash(Stream s) { using (var h=SHA256.Create()) return BitConverter.ToString(h.ComputeHash(s)).Replace("-",""); }
        internal static string Hash(byte[] b) { using(var s=new MemoryStream(b,false)) return Hash(s); }
        internal static string HashFile(string p) { using(var s=File.OpenRead(p)) return Hash(s); }
        internal static bool CleanName(string path) {
            return path.Split('/').All(n => n.Length>0 && n!="." && n!=".." && n.TrimEnd(' ','.')==n &&
                n.IndexOfAny(Path.GetInvalidFileNameChars())<0 && !System.Text.RegularExpressions.Regex.IsMatch(n, @"^(CON|NUL|PRN|AUX|COM[1-9]|LPT[1-9])(\.|$)",System.Text.RegularExpressions.RegexOptions.IgnoreCase));
        }
        static Stream Resource(string name) { return Assembly.GetExecutingAssembly().GetManifestResourceStream(name); }
        static byte[] Bytes(string name) { using (var s=Resource(name)) using (var b=new MemoryStream()) { s.CopyTo(b); return b.ToArray(); } }
        static Dictionary<string,string> ReadMap(byte[] b) {
            var m=new JavaScriptSerializer().Deserialize<Dictionary<string,string>>(Encoding.UTF8.GetString(b));
            Require(m.Keys.All(CleanName) && m.Keys.Distinct(StringComparer.OrdinalIgnoreCase).Count()==m.Count && m.Values.All(v=>System.Text.RegularExpressions.Regex.IsMatch(v,"^[0-9A-F]{64}$")), "Invalid bundle manifest");
            return m;
        }
        internal Bundle() {
            OldManifest=Bytes("old"); NewManifest=Bytes("new"); var baseline=Bytes("platform");
            Require(Hash(OldManifest)==BasePin && Hash(baseline)==PayloadPin,"Base package mismatch");
            Old=ReadMap(OldManifest); New=ReadMap(NewManifest); Platform=ReadMap(baseline); NewPin=Hash(NewManifest);
            Require(Platform.Count==1071 && Old.Keys.All(New.ContainsKey), "Release inventory mismatch");
            var changed=new HashSet<string>(New.Keys.Where(k=>!Old.ContainsKey(k)||Old[k]!=New[k]),StringComparer.Ordinal);
            Require(changed.All(k=>k=="r2_forest.py" || k.StartsWith("forest/",StringComparison.Ordinal)),"Only approved forest files may be updated");
            delta=new ZipArchive(Resource("delta"),ZipArchiveMode.Read);
            Require(delta.Entries.Count==changed.Count && changed.SetEquals(delta.Entries.Select(e=>e.FullName)), "Patch entries differ from manifest");
            foreach(var e in delta.Entries) using(var s=e.Open()) Require(Hash(s)==New[e.FullName], "Embedded patch hash mismatch: "+e.FullName);
        }
        internal Stream OpenPatch(string k) { return delta.GetEntry(k).Open(); }
        public void Dispose() { delta.Dispose(); }
    }

    // Production uses a single fixed application directory. Fixture roots are supplied only by the separate test entry point.
    internal sealed class ProductSwitch {
        readonly Bundle b;
        readonly bool production;
        internal readonly string App, Release, Work, Live, Manifest;
        internal ProductSwitch(string app,Bundle bundle,bool enforceAcl) {
            App=app; b=bundle; production=enforceAcl; Release=Path.Combine(App,Bundle.Release);
            Work=Path.Combine(App,"forest-update-"+b.NewPin.Substring(0,16)); Live=Path.Combine(Release,Bundle.Product); Manifest=Path.Combine(Release,Bundle.Manifest);
        }
        void Check(string p) { Security.PathChain(p); if(production) Security.Restricted(p,false); }
        internal void MakeDir(string p) {
            if(!Directory.Exists(p)) {
                if(production) Directory.CreateDirectory(p,Security.FolderAcl(true));
                else Directory.CreateDirectory(p);
            }
            Check(p);
        }
        internal FileStream Create(string p) {
            return production ? new FileStream(p,FileMode.CreateNew,System.Security.AccessControl.FileSystemRights.FullControl,FileShare.None,16384,FileOptions.WriteThrough,Security.FileAcl(true)) :
                new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None);
        }
        void Walk(string dir,string prefix,Action<string,string> visit,Func<string,bool> skip) {
            Check(dir);
            foreach(string p in Directory.EnumerateFileSystemEntries(dir)) {
                var k=prefix+Path.GetFileName(p);
                if(skip!=null && skip(k)) { Security.PathChain(p); continue; }
                Check(p);
                if(Directory.Exists(p)) Walk(p,k+"/",visit,skip);
                else visit(k,p);
            }
        }
        internal void CheckPlatform() {
            var priorNames=new HashSet<string>(new[]{"forest-update-FF03A84310EF1A5C","forest-update-506FE65A88713873","forest-update-"+Bundle.BasePin.Substring(0,16)},StringComparer.Ordinal);
            foreach(string folder in priorNames) {
                string priorWork=Path.Combine(App,folder);
                if(!Directory.Exists(priorWork)) continue;
                Check(priorWork);
                Bundle.Require(!File.Exists(Path.Combine(priorWork,"pending")),"Previous updater transaction is still pending");
            }
            var seen=new HashSet<string>(StringComparer.Ordinal);
            string product=Bundle.Release+"/"+Bundle.Product, manifest=Bundle.Release+"/"+Bundle.Manifest;
            Walk(App,"",delegate(string k,string p){
                string expected; Bundle.Require(b.Platform.TryGetValue(k,out expected) && Bundle.HashFile(p)==expected,"Unexpected installed file: "+k);
                seen.Add(k);
            },k=>k==Path.GetFileName(Work) || priorNames.Contains(k) || k==product || k==manifest);
            Bundle.Require(seen.Count==b.Platform.Keys.Count(k=>k!=manifest && !k.StartsWith(product+"/",StringComparison.Ordinal)),"Missing installed platform files");
        }
        // 0 = absent, 1 = complete previous version, 2 = complete forest version.
        internal int Version(string path) {
            if(!Directory.Exists(path)) { Bundle.Require(!File.Exists(path),"Unexpected file in directory slot: "+path); return 0; }
            var found=new Dictionary<string,string>(StringComparer.Ordinal);
            Walk(path,"",(k,p)=>found.Add(k,Bundle.HashFile(p)),null);
            foreach(var pair in new[]{new{V=1,M=b.Old},new{V=2,M=b.New}})
                if(found.Count==pair.M.Count && found.All(kv=>pair.M.ContainsKey(kv.Key)&&pair.M[kv.Key]==kv.Value)) return pair.V;
            throw new InvalidDataException("Product directory does not match either approved version: "+path);
        }
        internal int ManifestVersion() {
            Check(Manifest);
            string h=Bundle.HashFile(Manifest);
            Bundle.Require(h==Bundle.BasePin || h==b.NewPin,"Unknown installed product manifest");
            return h==Bundle.BasePin ? 1 : 2;
        }
        internal string Slot(int v) { return Path.Combine(Work,v==1 ? "previous" : "forest"); }
        internal void Prepare() {
            int live=Version(Live), old=Version(Slot(1)), next=Version(Slot(2)); ManifestVersion();
            Bundle.Require((live==1 ? old==0 : old==1) && (live==2 ? next==0 : next==0||next==2),"Ambiguous previous image or forest slot");
            if(live==2 || next==2) return;
            Bundle.Require(live==1,"Missing prepared forest image");
            string stage=Path.Combine(Work,"stage-"+Guid.NewGuid().ToString("N"));
            MakeDir(stage);
            foreach(var kv in b.New) {
                string dest=Path.Combine(stage,kv.Key.Replace('/','\\'));

                // Build intermediate directories with the explicit owner and read-only service ACL.
                string current=stage;
                foreach(var n in kv.Key.Split('/').Take(kv.Key.Split('/').Length-1)) { current=Path.Combine(current,n); MakeDir(current); }
                string oldHash;
                using(var s=b.Old.TryGetValue(kv.Key,out oldHash)&&oldHash==kv.Value ?
                        File.OpenRead(Path.Combine(Live,kv.Key.Replace('/','\\'))) : b.OpenPatch(kv.Key))
                using(var o=Create(dest)) { s.CopyTo(o); o.Flush(true); }
            }
            Bundle.Require(Version(stage)==2,"Staged candidate hash mismatch");
            Directory.Move(stage,Slot(2));
        }
        internal void Switch(int target,Action<int> checkpoint=null) {
            int live=Version(Live), manifest=ManifestVersion();
            int other=3-target;
            if(live!=target) {
                Bundle.Require(Version(Slot(target))==target, "Requested protected image is missing");
                if(live!=0) {
                    Bundle.Require(live==other && Version(Slot(other))==0, "Existing backup collision");
                    Directory.Move(Live,Slot(other)); if(checkpoint!=null) checkpoint(1);
                } else Bundle.Require(Version(Slot(other))==other,"Interrupted transaction lacks recovery image");
                Directory.Move(Slot(target),Live); if(checkpoint!=null) checkpoint(2);
            }
            if(manifest!=target) {
                string temp=Path.Combine(Work,"manifest-"+Guid.NewGuid().ToString("N"));
                byte[] bytes=target==1 ? b.OldManifest : b.NewManifest;
                using(var s=Create(temp)) { s.Write(bytes,0,bytes.Length); s.Flush(true); }
                File.Replace(temp,Manifest,null); if(checkpoint!=null) checkpoint(3);
            }
            Bundle.Require(Version(Live)==target && ManifestVersion()==target,"Committed release did not verify");
        }
        internal bool Pending() {
            string p=Path.Combine(Work,"pending");
            if(!File.Exists(p)) return false;
            Check(p); Bundle.Require(new FileInfo(p).Length==1 && File.ReadAllBytes(p)[0]==1,"Unexpected pending marker");
            return true;
        }
        internal void Mark() { using(var s=Create(Path.Combine(Work,"pending"))) { s.WriteByte(1); s.Flush(true); } }
        internal void Done() { File.Move(Path.Combine(Work,"pending"),Path.Combine(Work,"completed-"+Guid.NewGuid().ToString("N"))); }
        internal FileStream Lock() {
            string p=Path.Combine(Work,"update.lock");
            if(File.Exists(p)) { Check(p); return File.Open(p,FileMode.Open,FileAccess.ReadWrite,FileShare.None); }
            return Create(p);
        }
    }
}


