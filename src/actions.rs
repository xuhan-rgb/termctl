use std::thread;
use std::time::Duration;

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

pub fn close(pids: &[i32]) -> Vec<(i32, Result<(), String>)> {
    close_with_grace(pids, Duration::from_millis(2000))
}

pub fn close_with_grace(pids: &[i32], grace: Duration) -> Vec<(i32, Result<(), String>)> {
    // 第一轮：SIGHUP（等同关闭终端的挂断，让 claude 走退出流程）
    for &pid in pids {
        unsafe {
            libc::kill(pid, libc::SIGHUP);
        }
    }
    thread::sleep(grace);
    // 第二轮：残留 SIGKILL
    pids.iter()
        .map(|&pid| {
            if !alive(pid) {
                return (pid, Ok(()));
            }
            let r = unsafe { libc::kill(pid, libc::SIGKILL) };
            if r == 0 {
                (pid, Ok(()))
            } else {
                (pid, Err(std::io::Error::last_os_error().to_string()))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn close_terminates_real_process() {
        let mut child = Command::new("sleep").arg("100").spawn().unwrap();
        let pid = child.id() as i32;
        let res = close_with_grace(&[pid], Duration::from_millis(200));
        assert_eq!(res.len(), 1);
        assert!(res[0].1.is_ok());
        let status = child.wait().unwrap();
        assert!(!status.success());
    }
}
