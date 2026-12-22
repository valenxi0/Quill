//! How much memory the PC and its graphics card have left.

use quill_core::residency::Room;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_DESC1};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE,
    PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MB: u64 = 1 << 20;
/// An integrated GPU has less than this of its own and uses the PC's memory.
const OWN_MEMORY: u64 = 2048 * MB;

/// Watches the memory from one thread.
pub struct Memory {
    dxgi: Option<IDXGIFactory1>,
    card: Option<Card>,
}

impl Memory {
    pub fn watch() -> Self {
        let dxgi = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok();
        let card = dxgi.as_ref().and_then(Card::largest);
        Self { dxgi, card }
    }

    /// Whether a graphics driver was installed, removed or restarted since the
    /// last call.
    pub fn card_changed(&mut self) -> bool {
        let changed = self.dxgi.as_ref().is_some_and(|d| !unsafe { d.IsCurrent() }.as_bool());
        if changed {
            *self = Self::watch();
        }
        changed
    }

    pub fn room(&self) -> Room {
        let pc = free_on_pc().map_or(Room::Plenty, |free| Room::of(free, 1536 * MB, 4096 * MB));
        // S1-mini takes about 1 GB there.
        let card = self.card.as_ref().and_then(Card::free).map_or(Room::Plenty, |free| Room::of(free, 768 * MB, 2304 * MB));
        pc.tighter(card)
    }
}

fn free_on_pc() -> Option<u64> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.ullAvailPhys)
}

/// The card with the most memory of its own. Its use comes from Task Manager's
/// counter: DXGI's own budget for a process stays the same while a game fills
/// the card.
struct Card {
    total: u64,
    query: PDH_HQUERY,
    used: PDH_HCOUNTER,
}

impl Card {
    fn largest(dxgi: &IDXGIFactory1) -> Option<Self> {
        let desc: DXGI_ADAPTER_DESC1 = (0..)
            .map_while(|i| unsafe { dxgi.EnumAdapters1(i) }.ok())
            .filter_map(|adapter| unsafe { adapter.GetDesc1() }.ok())
            .max_by_key(|d| d.DedicatedVideoMemory)?;
        let total = desc.DedicatedVideoMemory as u64;
        if total < OWN_MEMORY {
            return None;
        }
        let id = desc.AdapterLuid;
        let path = format!(r"\GPU Adapter Memory(luid_0x{:08X}_0x{:08X}_phys_0)\Dedicated Usage", id.HighPart, id.LowPart);
        let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut card = Self { total, query: PDH_HQUERY::default(), used: PDH_HCOUNTER::default() };
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut card.query) != 0
                || PdhAddEnglishCounterW(card.query, PCWSTR(path.as_ptr()), 0, &mut card.used) != 0
            {
                log::info!("graphics memory use is not available");
                return None;
            }
        }
        Some(card)
    }

    fn free(&self) -> Option<u64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let used = unsafe {
            if PdhCollectQueryData(self.query) != 0 || PdhGetFormattedCounterValue(self.used, PDH_FMT_LARGE, None, &mut value) != 0 {
                return None;
            }
            value.Anonymous.largeValue
        };
        Some(self.total.saturating_sub(used.max(0) as u64))
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_memory_of_this_pc() {
        assert!(free_on_pc().unwrap() > 0);
        let mut memory = Memory::watch();
        assert!(!memory.card_changed());
        // A PC without a graphics card has no `card`; one with a card can read it.
        if let Some(card) = &memory.card {
            let free = card.free().expect("the counter answers");
            println!("{} of {} MB free on the card, room {:?}", free / MB, card.total / MB, memory.room());
            assert!(free <= card.total);
        }
    }
}
