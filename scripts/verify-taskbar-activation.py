import ctypes as c, ctypes.wintypes as w, json, os, pathlib, subprocess, time
u=c.windll.user32;CB=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
u.EnumWindows.argtypes=[CB,w.LPARAM];u.EnumChildWindows.argtypes=[w.HWND,CB,w.LPARAM];u.GetClassNameW.argtypes=[w.HWND,w.LPWSTR,c.c_int];u.GetWindowTextW.argtypes=[w.HWND,w.LPWSTR,c.c_int];u.GetWindowRect.argtypes=[w.HWND,c.POINTER(w.RECT)];u.IsWindowVisible.argtypes=[w.HWND];u.IsIconic.argtypes=[w.HWND];u.ShowWindowAsync.argtypes=[w.HWND,c.c_int];u.GetWindowThreadProcessId.argtypes=[w.HWND,c.POINTER(w.DWORD)];u.SetCursorPos.argtypes=[c.c_int,c.c_int];u.mouse_event.argtypes=[w.DWORD,w.DWORD,w.DWORD,w.DWORD,c.c_size_t]
def windows(pid=None):
 out=[]
 @CB
 def cb(h,_):
  p=w.DWORD();u.GetWindowThreadProcessId(h,c.byref(p));
  if pid is not None and p.value!=pid:return True
  cls=c.create_unicode_buffer(256);title=c.create_unicode_buffer(256);u.GetClassNameW(h,cls,256);u.GetWindowTextW(h,title,256);r=w.RECT();u.GetWindowRect(h,c.byref(r));out.append((h,cls.value,title.value,r));return True
 u.EnumWindows(cb,0);return out
def child_buttons(parent):
 out=[]
 @CB
 def cb(h,_):
  cls=c.create_unicode_buffer(128);title=c.create_unicode_buffer(256);r=w.RECT();u.GetClassNameW(h,cls,128);u.GetWindowTextW(h,title,256);u.GetWindowRect(h,c.byref(r));out.append((h,cls.value,title.value,r));return True
 u.EnumChildWindows(parent,cb,0);return out
def wait(fn):
 d=time.monotonic()+8
 while time.monotonic()<d:
  x=fn()
  if x:return x
  time.sleep(.05)
 raise AssertionError('timeout')
def click(x,y):
 assert u.SetCursorPos(x,y);u.mouse_event(2,0,0,0,0);u.mouse_event(4,0,0,0,0)
root=pathlib.Path(__file__).resolve().parents[1];report=json.loads((root/'artifacts/latest-package.json').read_text());exe=pathlib.Path(report['directory'])/'WindowLockMasterRust.exe';data=root/'artifacts'/('taskbar-verify-'+str(int(time.time())));env=dict(os.environ,WLM_TEST_WORK='3000,150,800,520');p=subprocess.Popen([str(exe),'--readonly','--data-dir',str(data)],cwd=exe.parent,env=env)
try:
 main=wait(lambda: next((x for x in windows(p.pid) if x[2].startswith('WindowLockMaster Rust')),None));trays=windows();taskbars=[x for x in trays if x[1] in ('Shell_TrayWnd','Shell_SecondaryTrayWnd')];assert len(taskbars)>=2
 click(taskbars[0][3].left+20,taskbars[0][3].top+20);time.sleep(.3)
 candidates=[]
 for h,cls,title,r in taskbars:
  for ch,ccls,ctitle,cr in child_buttons(h):
   if 'WindowLockMaster Rust' in ctitle:candidates.append((ch,cr))
 if candidates:
  u.ShowWindowAsync(main[0],6);time.sleep(.4);h,r=candidates[0];click((r.left+r.right)//2,(r.top+r.bottom)//2);time.sleep(1)
 log=(data/'ui.log').read_text(encoding='utf-8') if (data/'ui.log').exists() else ''
 assert 'ERROR' not in log,log
 print('taskbars=',[(x[1],x[3].left,x[3].top,x[3].right,x[3].bottom) for x in taskbars]);print('taskbar_button_candidates=',len(candidates));print('log=',log)
finally:p.terminate();p.wait(timeout=5)