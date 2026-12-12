use crate::flair_boost::plan_b::PlanBSource;

#[derive(Default)]
pub(super) struct WriteLog {
    commentary: u64,
    pressing: u64,
}

impl WriteLog {
    pub(super) fn record(&mut self, source: PlanBSource) -> bool {
        let count = match source {
            PlanBSource::B1Commentary => &mut self.commentary,
            PlanBSource::B2Pressing => &mut self.pressing,
        };
        *count += 1;
        *count == 1 || count.is_multiple_of(200)
    }
}
