use serde_json::{Value, json};
use windows::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE, HLOCAL, LocalFree},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{
            GetCurrentProcess, GetProcessTimes, GetThreadDescription, GetThreadTimes, OpenProcess, OpenThread,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ, THREAD_QUERY_LIMITED_INFORMATION,
        },
    },
};

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: Each handle was opened by this measurement and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn process_stats(process: HANDLE) -> Value {
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
    memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: The live process handle permits queries and each output has the required size.
    unsafe {
        GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user).unwrap();
        GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb).unwrap();
    }
    json!({ "cpu100ns": ticks(kernel) + ticks(user), "privateBytes": memory.PrivateUsage,
        "workingSetBytes": memory.WorkingSetSize })
}

fn guest_worker_stats() -> Vec<Value> {
    // SAFETY: All Win32 calls operate on test-owned handles and initialized output buffers.
    unsafe {
        let snapshot = OwnedHandle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap());
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut next = Thread32First(snapshot.0, &mut entry);
        let mut workers = Vec::new();
        while next.is_ok() {
            if entry.th32OwnerProcessID == std::process::id()
                && let Ok(thread) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
            {
                let thread = OwnedHandle(thread);
                if let Ok(description) = GetThreadDescription(thread.0) {
                    let name = description.to_string();
                    let _ = LocalFree(Some(HLOCAL(description.0.cast())));
                    if name.is_ok_and(|name| name == "golden-extension-behavior") {
                        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
                        if GetThreadTimes(thread.0, &mut start, &mut end, &mut kernel, &mut user).is_ok() {
                            workers.push(json!({ "tid": entry.th32ThreadID, "cpu100ns": ticks(kernel) + ticks(user) }));
                        }
                    }
                }
            }
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            next = Thread32Next(snapshot.0, &mut entry);
        }
        workers
    }
}

pub(super) fn record(native_pid: u32) -> Value {
    // SAFETY: The PID came from the live helper's typed audit response.
    let helper = OwnedHandle(unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, native_pid).unwrap()
    });
    let workers = guest_worker_stats();
    assert!(!workers.is_empty(), "Expected the live guest behavior threads");
    json!({
        "helper": process_stats(helper.0),
        "host": process_stats(unsafe { GetCurrentProcess() }),
        "guestThreads": workers
    })
}
