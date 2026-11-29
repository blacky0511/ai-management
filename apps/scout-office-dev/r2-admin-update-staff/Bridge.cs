using System;
using System.IO;
using System.Linq;
using System.Net;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;

namespace ScoutUpdate {
    internal static class Bridge {
        const string Root=@"C:\ProgramData\ScoutOfficeR2\ForestBridge";
        static readonly string KeyPath=Path.Combine(Root,"bridge.key");
        internal static string OperatorSid() {
            dynamic scheduler=Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service",true));
            scheduler.Connect();
            dynamic t=scheduler.GetFolder(@"\").GetTask("ScoutOffice-WebBoard-Origin"), d=t.Definition;
            // COM may return a localized short name. Registered task XML carries the authoritative SID.
            var xml=new System.Xml.XmlDocument { XmlResolver=null };
            xml.LoadXml((string)t.Xml);
            var ns=new System.Xml.XmlNamespaceManager(xml.NameTable); ns.AddNamespace("t","http://schemas.microsoft.com/windows/2004/02/mit/task");
            var users=xml.SelectNodes("/t:Task/t:Principals/t:Principal/t:UserId",ns);
            Bundle.Require(users.Count==1 && users[0].InnerText.StartsWith("S-",StringComparison.Ordinal),"Missing canonical board operator SID");
            var sid=new SecurityIdentifier(users[0].InnerText);
            Bundle.Require(sid==WindowsIdentity.GetCurrent().User && sid.IsAccountSid() && (int)d.Principal.LogonType==3 &&
                (int)d.Principal.RunLevel==0 && (int)d.Actions.Count==1,"Run as the registered board operator with standard administrator consent");
            string home=Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            string readerHome=Path.Combine(home,@"workspace\ai-management\apps\scout-office-dev");
            dynamic a=d.Actions.Item(1);
            Bundle.Require((int)a.Type==0 && String.Equals((string)a.WorkingDirectory,readerHome,StringComparison.OrdinalIgnoreCase) &&
                String.Equals((string)a.Path,Path.Combine(home,@"AppData\Local\Programs\Python\Python312\pythonw.exe"),StringComparison.OrdinalIgnoreCase) &&
                String.Equals((string)a.Arguments,"-E -s -B -X utf8 \""+Path.Combine(readerHome,"village_reader.py")+"\" --board-origin",StringComparison.OrdinalIgnoreCase),
                "Unexpected board origin action");
            return sid.Value;
        }
        static void GrantRead(FileSystemSecurity a,string id,bool directory) {
            a.AddAccessRule(new FileSystemAccessRule(new SecurityIdentifier(id),directory?FileSystemRights.ReadAndExecute:FileSystemRights.Read,AccessControlType.Allow));
        }
        static void VerifyAcl(string path,string operatorSid) {
            Security.PathChain(path);
            FileSystemSecurity a=Directory.Exists(path)?(FileSystemSecurity)Directory.GetAccessControl(path):File.GetAccessControl(path);
            VerifyDescriptor(a,Directory.Exists(path),operatorSid);
        }
        internal static void VerifyDescriptor(FileSystemSecurity a,bool directory,string operatorSid) {
            var entries=a.GetAccessRules(true,true,typeof(SecurityIdentifier)).Cast<FileSystemAccessRule>().ToArray();
            var expected=new[]{Security.Admin,Security.SystemSid,Security.Service,operatorSid};
            Bundle.Require(a.AreAccessRulesProtected && a.GetOwner(typeof(SecurityIdentifier)).Value==Security.Admin &&
                entries.Length==4 && entries.Select(x=>x.IdentityReference.Value).Distinct().Count()==4 &&
                entries.All(x=>x.AccessControlType==AccessControlType.Allow && expected.Contains(x.IdentityReference.Value) &&
                    (x.PropagationFlags&PropagationFlags.InheritOnly)==0 &&
                    ((x.IdentityReference.Value==Security.Admin||x.IdentityReference.Value==Security.SystemSid) ?
                        x.FileSystemRights==FileSystemRights.FullControl :
                        x.FileSystemRights==((directory?FileSystemRights.ReadAndExecute:FileSystemRights.Read)|FileSystemRights.Synchronize))),"Unexpected board bridge ACL");
        }
        internal static FileSecurity KeyAcl(string operatorSid) {
            var a=Security.FileAcl(false); GrantRead(a,operatorSid,false); GrantRead(a,Security.Service,false); return a;
        }
        internal static string NewKey() {
            byte[] raw=new byte[32]; using(var rng=RandomNumberGenerator.Create()) rng.GetBytes(raw);
            return Convert.ToBase64String(raw).TrimEnd('=').Replace('+','-').Replace('/','_');
        }
        internal static byte[] KeyBytes(string path) {
            using(var s=File.Open(path,FileMode.Open,FileAccess.Read,FileShare.Read)) {
                Bundle.Require(s.Length==43,"Invalid board bridge key length");
                var data=new byte[43];
                using(var r=new BinaryReader(s)) data=r.ReadBytes(43);
                Bundle.Require(data.Length==43 && Regex.IsMatch(Encoding.ASCII.GetString(data),"^[A-Za-z0-9_-]{43}$"),"Invalid board bridge key format");
                return data;
            }
        }
        // Reuses the exact existing protected file. The final name becomes visible only after a complete write.
        internal static void EnsureKey(string dir,string operatorSid,bool protect) {
            if(!Directory.Exists(dir)) {
                var a=Security.FolderAcl(true); GrantRead(a,operatorSid,true);
                if(protect) Directory.CreateDirectory(dir,a); else Directory.CreateDirectory(dir);
            }
            Security.PathChain(dir); if(protect) VerifyAcl(dir,operatorSid);
            string file=Path.Combine(dir,"bridge.key");
            if(!File.Exists(file)) {
                string temp=Path.Combine(dir,"incoming-"+Guid.NewGuid().ToString("N"));
                var a=KeyAcl(operatorSid);
                using(var s=protect ? new FileStream(temp,FileMode.CreateNew,FileSystemRights.FullControl,FileShare.None,4096,FileOptions.WriteThrough,a) :
                                      new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                    byte[] data=Encoding.ASCII.GetBytes(NewKey()); s.Write(data,0,data.Length); s.Flush(true);
                }
                if(protect) VerifyAcl(temp,operatorSid);
                File.Move(temp,file);
            }
            Security.PathChain(file); if(protect) VerifyAcl(file,operatorSid); KeyBytes(file);
        }
        internal static void Provision() { EnsureKey(Root,OperatorSid(),true); }

        static string Hex(byte[] v) { return BitConverter.ToString(v).Replace("-","").ToLowerInvariant(); }
        static string Sign(byte[] key,string input) {
            using(var h=new HMACSHA256(key)) return Hex(h.ComputeHash(Encoding.ASCII.GetBytes(input)));
        }
        static string Hash(byte[] b) { using(var h=SHA256.Create()) return Hex(h.ComputeHash(b)); }
        internal static bool Ready() { return Ready(17886,KeyBytes(KeyPath)); }
        internal static bool Ready(int port,byte[] key) {
            const string path="/api/village/bridge-ready";
            string stamp=((long)(DateTime.UtcNow-new DateTime(1970,1,1)).TotalSeconds).ToString(System.Globalization.CultureInfo.InvariantCulture);
            string nonce=Guid.NewGuid().ToString("N");
            var req=(HttpWebRequest)WebRequest.Create("http://127.0.0.1:"+port+path);
            req.Proxy=null; req.AllowAutoRedirect=false; req.Timeout=req.ReadWriteTimeout=2000; req.KeepAlive=false;
            req.Headers["X-Scout-Bridge"]="v1."+stamp+"."+nonce+"."+Sign(key,"GET\n"+path+"\n"+stamp+"\n"+nonce+"\n"+Hash(new byte[0]));
            try {
                using(var res=(HttpWebResponse)req.GetResponse()) using(var s=res.GetResponseStream()) using(var r=new BinaryReader(s)) {
                    var raw=r.ReadBytes(129);
                    if(res.StatusCode!=HttpStatusCode.OK||raw.Length>128||res.Headers["X-Scout-Reply"]!=Sign(key,nonce+"\n200\n"+Hash(raw))) return false;
                    var doc=new JavaScriptSerializer().Deserialize<System.Collections.Generic.Dictionary<string,object>>(Encoding.UTF8.GetString(raw));
                    return doc!=null&&doc.ContainsKey("ok")&&Equals(doc["ok"],true);
                }
            } catch(WebException e) { if(e.Response!=null)e.Response.Close(); return false; }
        }
    }
}

