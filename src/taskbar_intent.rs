//! A taskbar click is a one-shot request, not permission to move whichever
//! window happened to be foreground when the mouse went down.
use std::{sync::{mpsc,Arc,Mutex,OnceLock},thread,time::{Duration,Instant}};
use windows::Win32::{Foundation::{HWND,LPARAM,POINT,WPARAM,LRESULT},Graphics::Gdi::{GetMonitorInfoW,MonitorFromPoint,MONITOR_DEFAULTTONEAREST,MONITORINFOEXW},System::Threading::GetCurrentThreadId,UI::WindowsAndMessaging::*};

pub const INTENT_TTL: Duration = Duration::from_millis(1500);
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct TaskbarIntent { pub monitor: String, pub created_at: Instant, pub sequence: u64 }
struct Pending { intent:TaskbarIntent, before:isize, point:POINT, released:bool, owner:u32, released_at:Option<Instant> }
#[derive(Default)]
struct State { sequence:u64, pending:Option<Pending> }
#[derive(Clone,Default)]
pub struct TaskbarIntentStore(Arc<Mutex<State>>);
impl TaskbarIntentStore {
    fn press(&self,before:isize,point:POINT,monitor:String,now:Instant){
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        state.sequence=state.sequence.wrapping_add(1);
        let intent=TaskbarIntent{monitor,created_at:now,sequence:state.sequence};
        let mut owner=0;
        if before!=0 {unsafe{GetWindowThreadProcessId(HWND(before as *mut _),Some(&mut owner));}}
        state.pending=Some(Pending{intent,before,point,released:false,owner,released_at:None});
    }
    fn clear(&self){self.0.lock().unwrap_or_else(|e|e.into_inner()).pending=None;}
    fn release(&self,point:POINT){
        let mut state=self.0.lock().unwrap_or_else(|e|e.into_inner());
        if let Some(click)=state.pending.as_mut(){
            if point.x.abs_diff(click.point.x)>6 || point.y.abs_diff(click.point.y)>6 {state.pending=None;}else{click.released=true;click.released_at=Some(Instant::now());}
        }
    }
    #[cfg(test)]
    fn take_activation(&self,foreground:isize,previous_minimized:bool,now:Instant)->Option<TaskbarIntent>{
        let mut state=self.0.lock().ok()?;
        take_locked(&mut state,foreground,previous_minimized,now)
    }
    pub fn activation(&self)->Option<(isize,u32,TaskbarIntent,Option<POINT>)>{
        let (before,seq,owner,point,release)={let s=self.0.lock().ok()?;let c=s.pending.as_ref()?;(c.before,c.intent.sequence,c.owner,c.point,c.released_at?)};
        let now=Instant::now();
        let foreground=unsafe{GetForegroundWindow()};
        let previous_minimized=before!=0 && unsafe{IsIconic(HWND(before as *mut _))}.as_bool();
        let mut pid=0;
        let ready=!foreground.0.is_null() && unsafe{IsWindowVisible(foreground)}.as_bool() && !unsafe{IsIconic(foreground)}.as_bool() && !matches!(class_name(foreground).as_str(),"Shell_TrayWnd"|"Shell_SecondaryTrayWnd"|"Progman"|"WorkerW"|"TaskListThumbnailWnd"|"#32768");
        if ready{unsafe{GetWindowThreadProcessId(foreground,Some(&mut pid));}}
        let id=if pid!=0 {foreground.0 as isize}else{0};
        // Explorer can minimize the original HWND or keep it active. Wait for
        // normal activation first, then require a verified button hit for both.
        let can_recall=(previous_minimized || (id==before && release.elapsed()>=Duration::from_millis(150)))
            && owner!=0 && release.elapsed()<Duration::from_millis(900) && unsafe {
            use windows::Win32::Graphics::Gdi::{MonitorFromWindow,MONITOR_DEFAULTTONULL};
            let prior=MonitorFromWindow(HWND(before as *mut _),MONITOR_DEFAULTTONULL);
            !prior.0.is_null() && prior!=MonitorFromPoint(point,MONITOR_DEFAULTTONEAREST)
        };
        let mut state=self.0.lock().ok()?;
        if state.pending.as_ref()?.intent.sequence!=seq{return None;}
        // Never send the window uncovered by a minimize to the other screen.
        let (selected,recall,click)=select_target(&mut state,id,previous_minimized,can_recall,now)?;
        Some((selected,if recall {owner}else{pid},click,recall.then_some(point)))
    }
}
pub fn should_consume_taskbar_activation(intent:Option<&TaskbarIntent>,foreground_matches:bool,_was_hidden_or_iconic:bool,now:Instant)->bool {foreground_matches&&intent.is_some_and(|i|now.saturating_duration_since(i.created_at)<=INTENT_TTL)}
fn class_name(hwnd:HWND)->String{let mut b=[0u16;64];let n=unsafe{GetClassNameW(hwnd,&mut b)};String::from_utf16_lossy(&b[..n.max(0) as usize])}
static GLOBAL_STORE:OnceLock<TaskbarIntentStore>=OnceLock::new();
unsafe extern "system" fn callback(code:i32,wparam:WPARAM,lparam:LPARAM)->LRESULT{
    if matches!(wparam.0 as u32,WM_LBUTTONDOWN|WM_LBUTTONUP|WM_RBUTTONDOWN|WM_MBUTTONDOWN) && code>=0 && lparam.0!=0 { if let Some(store)=GLOBAL_STORE.get(){
        match wparam.0 as u32 {
            WM_LBUTTONDOWN=>{
                store.clear();
                let point=(*(lparam.0 as *const MSLLHOOKSTRUCT)).pt;
                let root=GetAncestor(WindowFromPoint(point),GA_ROOT);
                if matches!(class_name(root).as_str(),"Shell_TrayWnd"|"Shell_SecondaryTrayWnd") {
                    let mut info=MONITORINFOEXW::default();info.monitorInfo.cbSize=std::mem::size_of_val(&info) as u32;
                    if GetMonitorInfoW(MonitorFromPoint(point,MONITOR_DEFAULTTONEAREST),&mut info.monitorInfo).as_bool(){
                        let n=info.szDevice.iter().position(|&x|x==0).unwrap_or(info.szDevice.len());
                        store.press(GetForegroundWindow().0 as isize,point,String::from_utf16_lossy(&info.szDevice[..n]),Instant::now());
                    }
                }
            }
            WM_LBUTTONUP=>store.release((*(lparam.0 as *const MSLLHOOKSTRUCT)).pt),
            WM_RBUTTONDOWN|WM_MBUTTONDOWN=>store.clear(),
            _=>{}
        }
    }}
    CallNextHookEx(None,code,wparam,lparam)
}
static HOOK_OWNER:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
pub fn request_shutdown(){
    let tid=HOOK_OWNER.swap(0,std::sync::atomic::Ordering::AcqRel);
    if tid!=0 {unsafe{let _=PostThreadMessageW(tid,WM_QUIT,WPARAM(0),LPARAM(0));}}
}
pub struct JoinHandle{thread:Option<thread::JoinHandle<()>>}
impl Drop for JoinHandle {
    fn drop(&mut self) {
        if let Some(worker) = self.thread.take() {
            request_shutdown();
            // The owner unhooks before WinUI teardown; bound the fallback wait.
            let deadline=Instant::now()+Duration::from_millis(80);
            while !worker.is_finished() && Instant::now()<deadline { thread::sleep(Duration::from_millis(1)); }
            if worker.is_finished(){let _=worker.join();return;}
            drop(worker);
        }
    }
}
pub fn start(store:TaskbarIntentStore)->Result<JoinHandle,String>{
    GLOBAL_STORE.set(store).map_err(|_|"taskbar capture already initialized".to_owned())?;
    let (tx,rx)=mpsc::sync_channel(0);
    let worker=thread::spawn(move||unsafe{
        let _=PeekMessageW(&mut MSG::default(),None,0,0,PM_NOREMOVE);
        let hook=match SetWindowsHookExW(WH_MOUSE_LL,Some(callback),None,0){Ok(h)=>h,Err(e)=>{let _=tx.send(Err(e.to_string()));return;}};
        if tx.send(Ok(GetCurrentThreadId())).is_ok(){
            let mut msg=MSG::default();while GetMessageW(&mut msg,None,0,0).0>0{let _=TranslateMessage(&msg);DispatchMessageW(&msg);}
        }
        let _=UnhookWindowsHookEx(hook);
        HOOK_OWNER.store(0,std::sync::atomic::Ordering::Release);
    });
    let thread_id=rx.recv_timeout(Duration::from_secs(2)).map_err(|e|e.to_string())??;
    HOOK_OWNER.store(thread_id,std::sync::atomic::Ordering::Release);
    Ok(JoinHandle{thread:Some(worker)})
}
fn take_locked(state:&mut State,foreground:isize,previous_minimized:bool,now:Instant)->Option<TaskbarIntent>{
        let click=state.pending.as_ref()?;
        if previous_minimized || now.saturating_duration_since(click.intent.created_at)>INTENT_TTL {state.pending=None;return None;}
        if !click.released || !should_consume_taskbar_activation(Some(&click.intent),foreground!=0 && foreground!=click.before,false,now){return None;}
        state.pending.take().map(|click|click.intent)
    }

#[cfg(test)]mod tests{use super::*;use std::time::Duration;
 #[test]fn expires_and_consumes_once(){let now=Instant::now();assert!(!should_consume_taskbar_activation(None,true,true,now));assert!(!should_consume_taskbar_activation(Some(&TaskbarIntent{monitor:"DISPLAY1".into(),created_at:now-Duration::from_millis(1501),sequence:1}),true,true,now));}
 #[test]fn requires_foreground_even_if_window_is_already_visible(){let now=Instant::now();let i=TaskbarIntent{monitor:"DISPLAY1".into(),created_at:now,sequence:1};assert!(!should_consume_taskbar_activation(Some(&i),false,false,now));assert!(should_consume_taskbar_activation(Some(&i),true,false,now));assert!(should_consume_taskbar_activation(Some(&i),true,true,now));}
}
#[cfg(test)]
mod activation_tests {
    use super::*;
    #[test]
    fn taskbar_activation_targets_an_external_foreground_window_once() {
        let store = TaskbarIntentStore::default();
        let now = Instant::now();
        store.press(101, POINT { x: 30, y: 40 }, "DISPLAY1".into(), now);
        store.release(POINT { x: 30, y: 40 });
        assert!(store.take_activation(101, false, now).is_none());
        let click = store.take_activation(202, false, now).expect("external window");
        assert_eq!(click.monitor, "DISPLAY1");
        assert!(store.take_activation(202, false, now).is_none());
    }
    #[test]
    fn minimize_does_not_move_the_uncovered_window() {
        let store=TaskbarIntentStore::default();
        let now=Instant::now();
        store.press(101,POINT::default(),"DISPLAY2".into(),now);
        store.release(POINT::default());
        assert!(store.take_activation(202,true,now).is_none());
        assert!(store.take_activation(303,false,now).is_none());
    }
    #[test]
    fn drag_or_expired_click_does_not_move_anything() {
        let store=TaskbarIntentStore::default();
        let now=Instant::now();
        store.press(101,POINT::default(),"DISPLAY2".into(),now);
        store.release(POINT{x:60,y:40});
        assert!(store.take_activation(202,false,now).is_none());
        store.press(101,POINT::default(),"DISPLAY2".into(),now);
        store.release(POINT::default());
        assert!(store.take_activation(202,false,now+INTENT_TTL+Duration::from_millis(1)).is_none());
    }
}
fn select_target(s:&mut State,fg:isize,minimized:bool,cross:bool,now:Instant)->Option<(isize,bool,TaskbarIntent)>{
    if minimized || (cross && fg!=0 && s.pending.as_ref()?.before==fg) {
        let c=s.pending.take()?;
        return (cross && c.released && c.before!=0 && now.saturating_duration_since(c.intent.created_at)<=INTENT_TTL)
            .then_some((c.before,true,c.intent));
    }
    take_locked(s,fg,false,now).map(|i|(fg,false,i))
}

#[cfg(test)]
mod recall_tests {
    use super::*;
    #[test]
    fn cross_screen_minimize_recalls_original_not_uncovered() {
        let store=TaskbarIntentStore::default();
        let now=Instant::now();
        store.press(101,POINT::default(),"DISPLAY1".into(),now);
        store.release(POINT::default());
        let mut s=store.0.lock().unwrap();
        let selected=select_target(&mut s,202,true,true,now).expect("cross-screen recall");
        assert_eq!(selected.0,101);
        assert!(selected.1);
        assert!(select_target(&mut s,202,true,true,now).is_none());
    }
    #[test]
    fn same_screen_minimize_is_native_and_unrelated_window_is_ignored() {
        let store=TaskbarIntentStore::default();
        let now=Instant::now();
        store.press(101,POINT::default(),"DISPLAY1".into(),now);
        store.release(POINT::default());
        let mut s=store.0.lock().unwrap();
        assert!(select_target(&mut s,202,true,false,now).is_none());
        assert!(select_target(&mut s,202,false,false,now).is_none());
    }
}
#[cfg(test)]
mod unchanged_test {
    use super::*;
    #[test]
    fn retained_foreground_requires_cross_screen_and_real_button_check() {
        let store=TaskbarIntentStore::default();
        let now=Instant::now();
        store.press(101,POINT::default(),"DISPLAY1".into(),now);
        store.release(POINT::default());
        let mut s=store.0.lock().unwrap();
        assert!(select_target(&mut s,101,false,false,now).is_none());
        let result=select_target(&mut s,101,false,true,now).expect("same foreground");
        assert_eq!((result.0,result.1),(101,true));
        assert!(select_target(&mut s,101,false,true,now).is_none());
    }
}
