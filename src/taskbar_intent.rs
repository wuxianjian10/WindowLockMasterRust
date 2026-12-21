use std::{sync::{mpsc,Arc,Mutex,OnceLock},thread,time::{Duration,Instant}};
use windows::Win32::{Foundation::{HWND,LPARAM,POINT,WPARAM,LRESULT},Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTONEAREST,MONITORINFOEXW,GetMonitorInfoW},System::Threading::GetCurrentThreadId,UI::WindowsAndMessaging::*};

pub const INTENT_TTL: Duration = Duration::from_millis(1500);
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct TaskbarIntent { pub monitor: String, pub created_at: Instant, pub sequence: u64 }
#[derive(Clone,Default)]
pub struct TaskbarIntentStore { inner: Arc<Mutex<Option<TaskbarIntent>>>, sequence: Arc<Mutex<u64>> }
impl TaskbarIntentStore {
 pub fn record(&self, point: POINT, class: &str, now: Instant) -> bool {
  if !matches!(class,"Shell_TrayWnd"|"Shell_SecondaryTrayWnd") { return false; }
  let monitor=unsafe{MonitorFromPoint(point,MONITOR_DEFAULTTONEAREST)};let mut info=MONITORINFOEXW::default();info.monitorInfo.cbSize=std::mem::size_of_val(&info) as u32;
  if !unsafe{GetMonitorInfoW(monitor,&mut info.monitorInfo)}.as_bool(){return false;}
  let len=info.szDevice.iter().position(|x|*x==0).unwrap_or(info.szDevice.len());let device=String::from_utf16_lossy(&info.szDevice[..len]);let mut seq=self.sequence.lock().unwrap();*seq+=1;*self.inner.lock().unwrap()=Some(TaskbarIntent{monitor:device,created_at:now,sequence:*seq});true
 }
 pub fn take_if_fresh(&self, now:Instant)->Option<TaskbarIntent>{let mut slot=self.inner.lock().unwrap();if slot.as_ref().is_some_and(|i|now.duration_since(i.created_at)<=INTENT_TTL){slot.take()}else{slot.take();None}}
 pub fn latest(&self)->Option<TaskbarIntent>{self.inner.lock().unwrap().clone()}
}
pub fn should_consume_taskbar_activation(intent:Option<&TaskbarIntent>, foreground_matches:bool, _was_hidden_or_iconic:bool, now:Instant)->bool {foreground_matches&&intent.is_some_and(|i|now.duration_since(i.created_at)<=INTENT_TTL)}
fn class_name(hwnd:HWND)->String{let mut b=[0u16;64];let n=unsafe{GetClassNameW(hwnd,&mut b)};String::from_utf16_lossy(&b[..n.max(0) as usize])}
static GLOBAL_STORE:OnceLock<TaskbarIntentStore>=OnceLock::new();
fn hook_thread()->JoinHandle{let(ready_tx,ready_rx)=mpsc::sync_channel(1);let thread=thread::spawn(move||unsafe{let tid=GetCurrentThreadId();let _=PeekMessageW(&mut MSG::default(),None,0,0,PM_NOREMOVE);let cb=Some(callback as unsafe extern "system" fn(i32,WPARAM,LPARAM)->LRESULT);let hook=SetWindowsHookExW(WH_MOUSE_LL,cb,None,0).ok();let _=ready_tx.send(tid);let mut msg=MSG::default();while GetMessageW(&mut msg,None,0,0).0>0{TranslateMessage(&msg);DispatchMessageW(&msg);}if let Some(h)=hook{if !h.is_invalid(){let _=UnhookWindowsHookEx(h);}}});let thread_id=ready_rx.recv_timeout(Duration::from_secs(2)).unwrap_or(0);JoinHandle{thread:Some(thread),thread_id}}
pub struct JoinHandle{thread:Option<thread::JoinHandle<()>>,thread_id:u32}
impl Drop for JoinHandle{fn drop(&mut self){if let Some(t)=self.thread.take(){if self.thread_id!=0{unsafe{let _=PostThreadMessageW(self.thread_id,WM_QUIT,WPARAM(0),LPARAM(0));}}let _=t.join();}}}
unsafe extern "system" fn callback(code:i32,wparam:WPARAM,lparam:LPARAM)->LRESULT{if code>=0&&wparam.0 as u32==WM_LBUTTONDOWN{let data=*(lparam.0 as *const MSLLHOOKSTRUCT);let root=GetAncestor(WindowFromPoint(data.pt),GA_ROOT);let class=class_name(root);if let Some(store)=GLOBAL_STORE.get(){let _=store.record(data.pt,&class,Instant::now());}}CallNextHookEx(None,code,wparam,lparam)}
pub fn start(store:TaskbarIntentStore)->JoinHandle{let _=GLOBAL_STORE.set(store);hook_thread()}
#[cfg(test)]mod tests{use super::*;use std::time::Duration;
 #[test]fn expires_and_consumes_once(){let now=Instant::now();assert!(!should_consume_taskbar_activation(None,true,true,now));assert!(!should_consume_taskbar_activation(Some(&TaskbarIntent{monitor:"DISPLAY1".into(),created_at:now-Duration::from_millis(1501),sequence:1}),true,true,now));}
 #[test]fn requires_foreground_even_if_window_is_already_visible(){let now=Instant::now();let i=TaskbarIntent{monitor:"DISPLAY1".into(),created_at:now,sequence:1};assert!(!should_consume_taskbar_activation(Some(&i),false,false,now));assert!(should_consume_taskbar_activation(Some(&i),true,false,now));assert!(should_consume_taskbar_activation(Some(&i),true,true,now));}
}