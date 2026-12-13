use std::cell::RefCell;
use std::sync::Arc;
use std::thread::LocalKey;

pub(crate) fn with_tls_slot<T: 'static, R>(
    slot: &'static LocalKey<RefCell<Option<(usize, u64, Arc<T>)>>>,
    owner: usize,
    cur_gen: u64,
    load_active: impl FnOnce() -> Arc<T>,
    f: impl FnOnce(u64, &Arc<T>) -> R,
) -> R {
    let mut load_opt = Some(load_active);
    let mut f_opt = Some(f);
    if let Ok(Some(res)) = slot.try_with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        let needs_refresh = !matches!(
            guard.as_ref(),
            Some((cached_owner, cached_gen, _)) if *cached_owner == owner && *cached_gen == cur_gen
        );
        if needs_refresh {
            let fresh = load_opt.take().unwrap()();
            *guard = Some((owner, cur_gen, fresh));
        }
        let arc_ref = &guard.as_ref().unwrap().2;
        Some(f_opt.take().unwrap()(cur_gen, arc_ref))
    }) {
        return res;
    }
    let fallback = load_opt.take().unwrap()();
    f_opt.take().unwrap()(cur_gen, &fallback)
}
