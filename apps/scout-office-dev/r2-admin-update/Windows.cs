using System;
using System.IO;
using System.Net;
using System.Net.NetworkInformation;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace ScoutUpdate {
    internal static class Security {
        internal const string Admin="S-1-5-32-544", SystemSid="S-1-5-18", Service="S-1-5-19";
        internal static void PathChain(string p) {
            for(string x=Path.GetFullPath(p); x!=null; x=Path.GetDirectoryName(x))
                Bundle.Require((File.GetAttributes(x)&FileAttributes.ReparsePoint)==0,"Linked path: "+x);
        }
        static SecurityIdentifier Sid(string sid) { return new SecurityIdentifier(sid); }
        static void Protect(FileSystemSecurity acl,bool dir,bool service) {
            acl.SetOwner(Sid(Admin)); acl.SetAccessRuleProtection(true,false);
            var inh=dir ? InheritanceFlags.ContainerInherit|InheritanceFlags.ObjectInherit : InheritanceFlags.None;
            foreach(var id in service ? new[]{Admin,SystemSid,Service} : new[]{Admin,SystemSid})
                acl.AddAccessRule(new FileSystemAccessRule(Sid(id),id==Service ? FileSystemRights.ReadAndExecute : FileSystemRights.FullControl,inh,PropagationFlags.None,AccessControlType.Allow));
        }
        internal static DirectorySecurity FolderAcl(bool service) { var a=new DirectorySecurity(); Protect(a,true,service); return a; }
        internal static FileSecurity FileAcl(bool service) { var a=new FileSecurity(); Protect(a,false,service); return a; }
        internal static void Restricted(string p,bool state) {
            FileSystemSecurity a=Directory.Exists(p) ? (FileSystemSecurity)Directory.GetAccessControl(p) : File.GetAccessControl(p);
            string owner=a.GetOwner(typeof(SecurityIdentifier)).Value;
            Bundle.Require(owner==Admin || owner==SystemSid,"Unexpected owner: "+p);
            var descriptor=new RawSecurityDescriptor(a.GetSecurityDescriptorBinaryForm(),0);
            Bundle.Require(descriptor.DiscretionaryAcl!=null,"Missing DACL: "+p);
            bool ba=false, sys=false, svc=false;
            foreach(FileSystemAccessRule r in a.GetAccessRules(true,true,typeof(SecurityIdentifier))) {
                var id=r.IdentityReference.Value;
                Bundle.Require(r.AccessControlType==AccessControlType.Allow && (id==Admin||id==SystemSid||id==Service),"Unexpected access rule: "+p);
                if(id==Service) {
                    var allowed=(state?FileSystemRights.Modify:FileSystemRights.ReadAndExecute)|FileSystemRights.Synchronize;
                    Bundle.Require((r.FileSystemRights&~allowed)==0,"Untrusted service write access: "+p);
                }
                if((r.PropagationFlags&PropagationFlags.InheritOnly)!=0) continue;
                ba|=id==Admin && (r.FileSystemRights&FileSystemRights.FullControl)==FileSystemRights.FullControl;
                sys|=id==SystemSid && (r.FileSystemRights&FileSystemRights.FullControl)==FileSystemRights.FullControl;
                svc|=id==Service && (r.FileSystemRights&FileSystemRights.ReadData)!=0;
            }
            Bundle.Require(ba&&sys&&svc,"Expected installation ACL missing: "+p);
        }
        internal static void TaskAcl(string sddl) {
            var a=new RawSecurityDescriptor(sddl);
            Bundle.Require((a.Owner.Value==Admin||a.Owner.Value==SystemSid)&&a.DiscretionaryAcl!=null,"Unexpected task owner or missing DACL");
            foreach(GenericAce g in a.DiscretionaryAcl) {
                var e=g as QualifiedAce;
                Bundle.Require(e!=null,"Unknown task permission type");
                if(e.AceQualifier!=AceQualifier.AccessAllowed || e.SecurityIdentifier.Value==Admin || e.SecurityIdentifier.Value==SystemSid) continue;
                const uint writers=0x500D0156; // GENERIC_WRITE / GENERIC_ALL, DELETE / DAC / OWNER, file and task write bits
                Bundle.Require((unchecked((uint)e.AccessMask)&writers)==0, "Task writable by an unexpected principal");
            }
        }
    }

    internal interface IDedicatedTask {
        bool Enabled { get; }
        bool Running { get; }
        void Stop();
        void Start();
    }

    internal sealed class ScoutTask : IDedicatedTask {
        const string Name="ScoutOfficeR2-Boot";
        readonly dynamic folder;
        readonly string app, release;
        internal ScoutTask(string program) {
            app=program; release=Path.Combine(app,Bundle.Release);
            dynamic scheduler=Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service",true));
            scheduler.Connect(); folder=scheduler.GetFolder(@"\"); Read();
        }
        dynamic Read() {
            dynamic t=folder.GetTask(Name), d=t.Definition, a=d.Actions.Item(1), p=d.Principal;
            string user=(string)p.UserId;
            if(!user.StartsWith("S-",StringComparison.Ordinal)) user=((SecurityIdentifier)new NTAccount(user).Translate(typeof(SecurityIdentifier))).Value;
            Bundle.Require((string)t.Path==@"\"+Name && (int)d.Actions.Count==1 && (int)a.Type==0 &&
                String.Equals((string)a.Path,Path.Combine(app,@"Python\python.exe"),StringComparison.OrdinalIgnoreCase) &&
                (string)a.Arguments=="-I -B -X utf8 \""+Path.Combine(release,"boot_supervisor.py")+"\"" &&
                String.Equals((string)a.WorkingDirectory,release,StringComparison.OrdinalIgnoreCase) &&
                user==Security.Service && (int)p.LogonType==5 && (int)p.RunLevel==0 && (int)d.Triggers.Count==1 &&
                (int)d.Triggers.Item(1).Type==8 && (bool)d.Triggers.Item(1).Enabled && (int)d.Settings.MultipleInstances==2,
                "Dedicated task definition differs from installation");
            Security.TaskAcl((string)t.GetSecurityDescriptor(7)); return t;
        }
        public bool Enabled { get { return (bool)Read().Enabled; } }
        public bool Running { get { return (int)Read().GetInstances(0).Count==1; } }
        public void Stop() {
            dynamic t=Read(); if((bool)t.Enabled) t.Enabled=false;
            if((int)t.GetInstances(0).Count>0) t.Stop(0);
            for(int i=0;i<120;++i) {
                if((int)t.GetInstances(0).Count==0 && !IPGlobalProperties.GetIPGlobalProperties().GetActiveTcpListeners().Any(e=>e.Port==17883||e.Port==17884)) return;
                Thread.Sleep(250);
            }
            throw new IOException("Dedicated task or listener failed to stop");
        }
        public void Start() {
            dynamic t=Read(); if(!(bool)t.Enabled) t.Enabled=true;
            if((int)t.GetInstances(0).Count==0) t.Run(null);
        }
    }

    internal static class Health {
        const string Host="scout.andgivemarketing.com";
        static bool Response(int port,string path,string host,int expected,Func<HttpWebResponse,bool> validate=null) {
            var r=(HttpWebRequest)WebRequest.Create("http://127.0.0.1:"+port+path);
            r.Proxy=null; r.AllowAutoRedirect=false; r.Timeout=r.ReadWriteTimeout=1800; r.KeepAlive=false;
            if(host!=null) r.Host=host;
            HttpWebResponse res;
            try { res=(HttpWebResponse)r.GetResponse(); }
            catch(WebException e) { res=e.Response as HttpWebResponse; if(res==null) return false; }
            using(res) return (int)res.StatusCode==expected && (validate==null||validate(res));
        }
        static bool Data(HttpWebResponse res,string key,Type type) {
            if(!res.ContentType.StartsWith("application/json",StringComparison.OrdinalIgnoreCase)) return false;
            using(var input=res.GetResponseStream()) using(var data=new MemoryStream()) {
                byte[] page=new byte[8192]; int got;
                while((got=input.Read(page,0,page.Length))>0) { if(data.Length+got>2*1024*1024) return false; data.Write(page,0,got); }
                object item;
                var json=new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(Encoding.UTF8.GetString(data.ToArray()));
                return json!=null && json.TryGetValue(key,out item) && ((key=="record" && item==null) || type.IsInstanceOfType(item));
            }
        }
        internal static bool Backend() {
            return Response(17886,"/api/village/operating-case-a",null,200,r=>Data(r,"record",typeof(IDictionary))) &&
                Response(17886,"/api/village/project-orders",null,200,r=>Data(r,"orders",typeof(IList)));
        }
        internal static bool LoginBanner() {
            return Response(17883,"/login",Host,200,res=>{
                using(var stream=res.GetResponseStream()) using(var reader=new BinaryReader(stream)) {
                    var raw=reader.ReadBytes(512*1024+1);
                    if(raw.Length>512*1024) return false;
                    var html=Encoding.UTF8.GetString(raw);
                    const string marker="data:image/webp;base64,";
                    int start=html.IndexOf(marker,StringComparison.Ordinal);
                    if(start<0) return false;
                    start+=marker.Length;
                    int end=html.IndexOf('"',start);
                    if(end<=start) return false;
                    try {
                        return Bundle.Hash(Convert.FromBase64String(html.Substring(start,end-start)))==
                            "454C69C94B9C0D00294C5361B1779B98B35134D9081C0DD492E4BFDFDE3DE6F9";
                    } catch(FormatException) { return false; }
                }
            });
        }
        internal static bool Ready() {
            return Response(17883,"/login",Host,200,r=>r.ContentType.StartsWith("text/html",StringComparison.OrdinalIgnoreCase)) &&
                Response(17883,"/office",Host,303,r=>r.Headers["Location"]=="/login") &&
                Response(17883,"/api/state",Host,401) && Response(17883,"/api/village/operating-case-a",Host,401) &&
                Response(17883,"/api/village/project-orders",Host,401) && Response(17883,"/login","invalid.test",403) &&
                Response(17884,"/ready",null,200);
        }
        internal static void Wait(ScoutTask t) {
            var until=DateTime.UtcNow.AddSeconds(125);
            do { if(t.Enabled && t.Running && Ready()) return; Thread.Sleep(800); } while(DateTime.UtcNow<until);
            throw new IOException("Task, local gateway, anonymous routes or dedicated tunnel failed readiness");
        }
    }

    internal static class Program {
        const string App=@"C:\Program Files\ScoutOfficeR2", Data=@"C:\ProgramData\ScoutOfficeR2";
        static void CheckSource() {
            string exe=System.Reflection.Assembly.GetExecutingAssembly().Location, dir=Path.GetDirectoryName(exe);
            var marker=@"C:\Program Files\ScoutForestUpdate-";
            Guid guid;
            Bundle.Require(Environment.Is64BitProcess && dir.StartsWith(marker,StringComparison.OrdinalIgnoreCase) &&
                Guid.TryParseExact(dir.Substring(marker.Length),"N",out guid) && Path.GetFileName(exe)=="ScoutForestUpdate.exe" &&
                Directory.GetFileSystemEntries(dir).Length==1,"Launch the verified standalone copy in its protected directory");
            Security.PathChain(exe);
            foreach(string p in new[]{dir,exe}) {
                FileSystemSecurity a=Directory.Exists(p)? (FileSystemSecurity)Directory.GetAccessControl(p):File.GetAccessControl(p);
                Bundle.Require(a.GetOwner(typeof(SecurityIdentifier)).Value==Security.Admin && a.AreAccessRulesProtected &&
                    new RawSecurityDescriptor(a.GetSecurityDescriptorBinaryForm(),0).DiscretionaryAcl!=null &&
                    a.GetAccessRules(true,true,typeof(SecurityIdentifier)).Cast<FileSystemAccessRule>().All(r=>r.IdentityReference.Value==Security.Admin||r.IdentityReference.Value==Security.SystemSid), "Unprotected executable");
            }
        }
        static void Preflight() {
            foreach(string p in new[]{App,Data,Path.Combine(Data,"Auth"),Path.Combine(Data,"Connector"),Path.Combine(Data,"State"),
                Path.Combine(Data,@"Auth\admin-verifier.json"),Path.Combine(Data,@"Connector\connector.token")}) {
                Security.PathChain(p); Security.Restricted(p,p==Path.Combine(Data,"State"));
            }
        }
        static void Run(Bundle b,bool apply) {
            CheckSource(); Preflight(); var t=new ScoutTask(App); var s=new ProductSwitch(App,b,true);
            var previous=Path.Combine(App,"forest-update-"+Bundle.BasePin.Substring(0,16));
            string guard=Path.Combine(previous,"update.lock");
            Security.PathChain(guard); Security.Restricted(guard,false);
            // Exclude the deployed updater throughout staging and commit.
            using(File.Open(guard,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
                s.CheckPlatform();
                Deploy(s,apply,t,()=>Health.Backend()&&Bridge.Ready(),
                    ()=>Health.Ready()&&(s.ManifestVersion()!=2 || Health.LoginBanner()),
                    ()=>{ Health.Wait(t); if(s.ManifestVersion()==2) Bundle.Require(Health.LoginBanner(),"New login photo did not verify"); });
            }
        }
        internal static void Deploy(ProductSwitch s,bool apply,IDedicatedTask t,Func<bool> backend,Func<bool> ready,Action wait) {
            s.CheckPlatform(); s.MakeDir(s.Work);
            using(s.Lock()) {
                s.CheckPlatform(); int initial=s.Version(s.Live), m=s.ManifestVersion(), target=apply?2:1;
                bool pending=s.Pending();
                if(!pending) Bundle.Require(initial!=0 && m==initial && t.Enabled,"Unknown installation state or intentionally disabled task");
                if(apply) Bundle.Require(backend(),"Forest origin failed ledger or authenticated bridge readiness");
                if(initial==target && m==target && t.Running && t.Enabled && ready()) { if(pending) s.Done(); Console.WriteLine("Verified requested release and gateway. No restart needed."); return; }
                if(!pending && apply) Bundle.Require(t.Running && ready(),"Current installation failed preflight health");
                if(!pending && initial==target) throw new IOException("Requested version is installed but service health needs investigation");
                s.Prepare();
                if(!pending) s.Mark();
                try {
                    t.Stop(); s.Switch(target); t.Start(); wait();
                    if(apply) Bundle.Require(backend(),"Read-only backend failed final health");
                    s.Done();
                } catch(Exception problem) {
                    // A pre-existing interrupted transaction can be recovered with the same binary and rollback argument.
                    if(!apply) throw;
                    try { t.Stop(); s.Switch(1); t.Start(); wait(); s.Done(); }
                    catch(Exception recovery) { throw new IOException("Update failed; recovery remains pending. "+problem.Message+" / "+recovery.Message); }
                    throw new IOException("Update failed; previous release restored and verified. "+problem.Message);
                }
            }
            Console.WriteLine("Verified dedicated task, login, unauthenticated API denial, host denial and local tunnel readiness.");
        }
        internal static int Main(string[] args) {
            try {
                Bundle.Require(args.Length==1&&(args[0]=="apply"||args[0]=="rollback"),"Expected apply or rollback");
                var id=new WindowsPrincipal(WindowsIdentity.GetCurrent());
                Bundle.Require(id.IsInRole(WindowsBuiltInRole.Administrator),"Use the verified administrator procedure");
                using(var b=new Bundle()) Run(b,args[0]=="apply"); return 0;
            } catch(Exception e) { Console.Error.WriteLine(e.Message); return 2; }
        }
    }
}

