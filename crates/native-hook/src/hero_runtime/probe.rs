pub(crate) type ProbeMatchKey = (usize, u32);

#[cfg(not(test))]
#[inline]
pub(crate) fn inc_lock() {}

#[cfg(not(test))]
#[inline]
pub(crate) fn inc_scan() {}

#[cfg(not(test))]
#[inline]
pub(crate) fn inc_lock_and_scan() {}

#[cfg(not(test))]
#[inline]
pub(crate) fn record_tick_counter(_counted: Option<(ProbeMatchKey, i32)>) {}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VisitProbe {
    pub locks: u32,
    pub scans: u32,
    pub tick_counter_after_count: Option<(ProbeMatchKey, i32)>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static VISIT_PROBE: std::cell::Cell<VisitProbe> = const {
        std::cell::Cell::new(VisitProbe {
            locks: 0,
            scans: 0,
            tick_counter_after_count: None,
        })
    };
}

#[cfg(test)]
pub(crate) fn inc_lock() {
    VISIT_PROBE.with(|p| {
        p.set(VisitProbe {
            locks: p.get().locks + 1,
            ..p.get()
        })
    });
}

#[cfg(test)]
pub(crate) fn inc_scan() {
    VISIT_PROBE.with(|p| {
        p.set(VisitProbe {
            scans: p.get().scans + 1,
            ..p.get()
        })
    });
}

#[cfg(test)]
pub(crate) fn inc_lock_and_scan() {
    VISIT_PROBE.with(|p| {
        p.set(VisitProbe {
            locks: p.get().locks + 1,
            scans: p.get().scans + 1,
            ..p.get()
        })
    });
}

#[cfg(test)]
pub(crate) fn record_tick_counter(counted: Option<(ProbeMatchKey, i32)>) {
    VISIT_PROBE.with(|p| {
        p.set(VisitProbe {
            tick_counter_after_count: counted,
            ..p.get()
        })
    });
}
