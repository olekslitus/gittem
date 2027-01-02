import os,sys,threading,time,ctypes as C
if len(sys.argv)>2: print("  new program runs %.2f s after exec"%(time.time()-float(sys.argv[1])),flush=True); sys.exit()
mode=os.environ["M"]; t0=time.time()
def say(s): print("  %.2f s: %s"%(time.time()-t0,s),flush=True)
cs=C.CDLL("/System/Library/Frameworks/CoreServices.framework/CoreServices"); cf=C.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
V=C.c_void_p
cf.CFStringCreateWithCString.restype=V; cf.CFStringCreateWithCString.argtypes=[V,C.c_char_p,C.c_uint32]
cf.CFArrayCreate.restype=V; cf.CFArrayCreate.argtypes=[V,C.POINTER(V),C.c_long,V]
cf.CFRunLoopGetCurrent.restype=V; cf.CFRunLoopStop.argtypes=[V]
CB=C.CFUNCTYPE(None,V,V,C.c_size_t,V,V,V); cb=CB(lambda *a:None)
cs.FSEventStreamCreate.restype=V; cs.FSEventStreamCreate.argtypes=[V,CB,V,V,C.c_uint64,C.c_double,C.c_uint32]
cs.FSEventStreamScheduleWithRunLoop.argtypes=[V,V,V]; cs.FSEventStreamStart.argtypes=[V]; cs.FSEventStreamStart.restype=C.c_ubyte
for f in("FSEventStreamStop","FSEventStreamInvalidate","FSEventStreamRelease"): getattr(cs,f).argtypes=[V]
def start():
    st={}
    def watch():
        s=cf.CFStringCreateWithCString(None,os.environ["D"].encode(),0x08000100); a=(V*1)(s); arr=cf.CFArrayCreate(None,a,1,None)
        st["s"]=cs.FSEventStreamCreate(None,cb,None,arr,0xFFFFFFFFFFFFFFFF,0.1,0x12); st["rl"]=cf.CFRunLoopGetCurrent()
        cs.FSEventStreamScheduleWithRunLoop(st["s"],st["rl"],V.in_dll(cf,"kCFRunLoopDefaultMode")); st["ok"]=cs.FSEventStreamStart(st["s"]); cf.CFRunLoopRun()
        # as notify does: on the run loop's own thread, once the loop ended
        for f in("FSEventStreamStop","FSEventStreamInvalidate","FSEventStreamRelease"): getattr(cs,f)(st["s"])
    st["t"]=threading.Thread(target=watch,daemon=True); st["t"].start(); time.sleep(2); assert st["ok"]==1; return st
a=start(); say("stream runs")
if mode!="running":
    cf.CFRunLoopStop(a["rl"]); a["t"].join(20); say("stopped, its thread ended: %s"%(not a["t"].is_alive()))
if mode=="restarted": start(); say("a second stream runs")
if mode=="wait30": time.sleep(30)
if mode in("spawn","exit"):
    import subprocess
    if mode=="spawn":
        say("spawn"); subprocess.Popen([sys.executable,__file__,str(time.time()),mode],start_new_session=True)
    say("exit"); sys.stdout.flush(); os._exit(0)
say("exec"); os.execv(sys.executable,[sys.executable,__file__,str(time.time()),mode])
