//! Who is using the microphone or the camera right now, as Windows tells it while it happens.
//!
//! Windows' own record of device use (the ConsentStore's LastUsedTimeStart, read by `devices()`) stopped being
//! updated on a recent Windows 11 build. These two sources work there,
//! without administrator rights, also for programs in a container (tried with a made-up program):
//! - the microphone: every capture device's audio sessions; one that is active belongs to a program recording
//! - the camera: Media Foundation's sensor activity monitor, which reports which processes stream from a camera
//!
//! Nothing heard or seen passes through here: only process ids.
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{Interface, implement};

#[implement(IMFSensorActivitiesReportCallback)]
struct Report {
    streaming: Arc<Mutex<BTreeSet<u32>>>,
}

impl IMFSensorActivitiesReportCallback_Impl for Report_Impl {
    fn OnActivitiesReport(&self, report: windows_core::Ref<IMFSensorActivitiesReport>) -> windows_core::Result<()> {
        let Some(r) = report.as_ref() else { return Ok(()) };
        // each report tells every camera's processes, streaming or not
        let mut now = BTreeSet::new();
        // SAFETY: COM calls on the report Media Foundation hands over for the length of this call
        unsafe {
            for i in 0..r.GetCount()? {
                let a = r.GetActivityReport(i)?;
                for j in 0..a.GetProcessCount()? {
                    let p = a.GetProcessActivity(j)?;
                    if p.GetStreamingState()?.as_bool() {
                        now.insert(p.GetProcessId()?);
                    }
                }
            }
        }
        *self.streaming.lock().unwrap_or_else(|p| p.into_inner()) = now;
        Ok(())
    }
}

pub struct Live {
    camera: Arc<Mutex<BTreeSet<u32>>>,
    monitor: Option<IMFSensorActivityMonitor>,
    devices: Option<IMMDeviceEnumerator>,
}

impl Live {
    /// Starts listening on this thread (it joins COM's multithreaded apartment and stays in it)
    pub fn start() -> Live {
        let camera = Arc::new(Mutex::new(BTreeSet::new()));
        // SAFETY: plain COM and Media Foundation start-up calls
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let monitor = MFStartup(MF_VERSION, MFSTARTUP_LITE).ok().and_then(|_| {
                let cb: IMFSensorActivitiesReportCallback = Report { streaming: camera.clone() }.into();
                let m = MFCreateSensorActivityMonitor(&cb).ok()?;
                m.Start().ok()?;
                Some(m)
            });
            let devices = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            Live { camera, monitor, devices }
        }
    }

    /// Whether each source works: (microphone, camera)
    pub fn working(&self) -> (bool, bool) {
        (self.devices.is_some(), self.monitor.is_some())
    }

    /// Processes recording from a microphone now
    pub fn microphone(&self) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        let Some(en) = &self.devices else { return out };
        // SAFETY: COM calls on objects this thread made
        unsafe {
            let Ok(col) = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return out };
            for i in 0..col.GetCount().unwrap_or(0) {
                let Ok(dev) = col.Item(i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let Ok(sessions) = mgr.GetSessionEnumerator() else { continue };
                for j in 0..sessions.GetCount().unwrap_or(0) {
                    let Ok(s) = sessions.GetSession(j) else { continue };
                    if s.GetState().is_ok_and(|st| st == AudioSessionStateActive)
                        && let Ok(s2) = s.cast::<IAudioSessionControl2>()
                        && let Ok(pid) = s2.GetProcessId()
                        && pid != 0
                    {
                        out.insert(pid);
                    }
                }
            }
        }
        out
    }

    /// Processes streaming from a camera now
    pub fn camera(&self) -> BTreeSet<u32> {
        self.camera.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(m) = self.monitor.take() {
            // SAFETY: the monitor this value started
            unsafe {
                let _ = m.Stop();
                let _ = MFShutdown();
            }
        }
    }
}
