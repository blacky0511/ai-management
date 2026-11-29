using System;
using System.IO;
using System.Linq;
namespace ScoutUpdate {
    internal static class Fixture {
        sealed class Fake : IDedicatedTask {
            public bool Enabled {get;set;} public bool Running {get;set;} public int Stops;
            public void Stop() { Stops++; Enabled=Running=false; }
            public void Start() { Enabled=Running=true; }
        }
        static void Yes(bool ok,string label) { if(!ok) throw new Exception(label); }
        static void Fail(Action op,string reason) {
            try { op(); } catch(Exception e) { Yes(e.Message.Contains(reason),"Wrong error: "+e.Message); return; }
            throw new Exception("Failure expected: "+reason);
        }
        internal static int Main(string[] args) {
            try {
                using(var b=new Bundle()) {
                    if(args.Length==3 && args[0]=="bridge-probe") {
                        Yes(Bridge.Ready(Int32.Parse(args[1]),Bridge.KeyBytes(args[2])),"C# signed origin readiness failed");
                        Console.WriteLine("Authenticated C# readiness probe and Python origin response match."); return 0;
                    }
                    if(args.Length==1 && args[0]=="origin-task") {
                        Yes(Bridge.OperatorSid()==System.Security.Principal.WindowsIdentity.GetCurrent().User.Value,"Incorrect board operator");
                        Console.WriteLine("Registered board origin action, principal SID and logon type matched."); return 0;
                    }
                    if(args.Length==1 && args[0]=="health") {
                        Yes(Health.Ready()&&Health.Backend(),"Loopback readiness not met");
                        Console.WriteLine("Loopback login, anonymous APIs, local tunnel and two read-only JSON shapes passed."); return 0;
                    }
                    if(args.Length==2 && args[0]=="link") {
                        var linked=new ProductSwitch(Path.GetFullPath(args[1]),b,false);
                        Fail(()=>linked.Version(linked.Live),"Linked path");
                        Console.WriteLine("NTFS junction rejected without following it."); return 0;
                    }
                    Yes(args.Length==1,"One temporary fixture root required");
                    var s=new ProductSwitch(Path.GetFullPath(args[0]),b,false);
                    string bridge=Path.Combine(Path.GetDirectoryName(s.App),"fixture-bridge");
                    string principal=System.Security.Principal.WindowsIdentity.GetCurrent().User.Value;
                    var descriptor=Bridge.KeyAcl(principal);
                    Bridge.VerifyDescriptor(descriptor,false,principal);
                    descriptor.AddAccessRule(new System.Security.AccessControl.FileSystemAccessRule(
                        new System.Security.Principal.SecurityIdentifier(principal),System.Security.AccessControl.FileSystemRights.Write,
                        System.Security.AccessControl.AccessControlType.Allow));
                    Fail(()=>Bridge.VerifyDescriptor(descriptor,false,principal),"Unexpected board bridge ACL");
                    Bridge.EnsureKey(bridge,principal,false);
                    string key=Path.Combine(bridge,"bridge.key");
                    var first=Bridge.KeyBytes(key); Bridge.EnsureKey(bridge,principal,false);
                    Yes(first.SequenceEqual(Bridge.KeyBytes(key)), "Rerun rotated bridge key");
                    File.WriteAllText(key,"incomplete");
                    Fail(()=>Bridge.EnsureKey(bridge,principal,false),"Invalid board bridge key");
                    s.CheckPlatform(); s.MakeDir(s.Work); s.Prepare();
                    Yes(s.Version(s.Live)==1 && s.Version(s.Slot(2))==2,"prepare kept old live");
                    for(int goal=2;goal>=1;--goal) {
                        for(int point=1;point<=3;point++) {
                            int step=point;
                            Fail(()=>s.Switch(goal,n=>{if(n==step)throw new IOException("simulated power loss");}),"power loss");
                            s.Prepare(); s.Switch(goal);
                            Yes(s.Version(s.Live)==goal&&s.ManifestVersion()==goal,"recovery after step "+step);
                            s.Switch(3-goal);
                        }
                        s.Switch(goal);
                    }
                    var task=new Fake{Enabled=true,Running=true};
                    Action<bool> deploy=x=>Program.Deploy(s,x,task,()=>true,()=>true,()=>{});
                    deploy(true); int stops=task.Stops; deploy(true); Yes(stops==task.Stops,"equivalent target restarted");
                    deploy(false); Yes(s.Version(s.Live)==1&&!s.Pending(),"manual rollback");
                    int waits=0;
                    Fail(()=>Program.Deploy(s,true,task,()=>true,()=>true,()=>{ if(++waits==1)throw new IOException("unhealthy"); }), "previous release restored");
                    Yes(s.Version(s.Live)==1&&s.ManifestVersion()==1&&task.Running&&!s.Pending(),"automatic rollback");
                    task.Enabled=false;
                    Fail(()=>deploy(true),"disabled task"); task.Enabled=true;
                    Fail(()=>Program.Deploy(s,true,task,()=>false,()=>true,()=>{}),"origin failed");
                    byte[] original=File.ReadAllBytes(s.Manifest); File.WriteAllText(s.Manifest,"{}");
                    Fail(()=>deploy(true),"Unknown installed product manifest"); File.WriteAllBytes(s.Manifest,original);
                    string testFile=Path.Combine(s.Live,"owner_login.py"); var before=File.ReadAllBytes(testFile);
                    File.AppendAllText(testFile,"#fixture modification"); Fail(()=>deploy(true),"does not match"); File.WriteAllBytes(testFile,before);
                    using(s.Lock()) Fail(()=>deploy(true),""); // OS file lock must exclude a second updater.
                    Security.TaskAcl("O:BAG:SYD:(A;;FA;;;BA)(A;;FA;;;SY)(A;;GR;;;AU)");
                    Fail(()=>Security.TaskAcl("O:BAG:SYD:(A;;GA;;;AU)"),"writable");
                    Yes(!Bundle.CleanName("../outside")&&!Bundle.CleanName("AUX.js")&&!Bundle.CleanName(@"forest/foo\bad"),"unsafe name accepted");
                    string junction=Path.Combine(s.Live,"fixture-link");
                    // The caller creates a junction between the two invocations to exercise Win32 reparse handling.
                    if(Directory.Exists(junction)) throw new Exception("Unexpected fixture junction");
                    Console.WriteLine("Passed both versions at all 6 interruption points; equivalent apply, explicit + health-triggered rollback, disabled task, backend gate, tamper, concurrency, ACL and path controls.");
                }
                return 0;
            } catch(Exception e) { Console.Error.WriteLine(e); return 1; }
        }
    }
}

