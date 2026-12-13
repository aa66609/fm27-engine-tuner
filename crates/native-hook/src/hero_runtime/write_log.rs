use crate::flair_boost::match_layout::MatchTickSource;

#[derive(Default)]
pub(super) struct WriteLog {
    commentary: u64,
    pressing: u64,
}

impl WriteLog {
    pub(super) fn record(&mut self, source: MatchTickSource) -> bool {
        let count = match source {
            MatchTickSource::Commentary => &mut self.commentary,
            MatchTickSource::Pressing => &mut self.pressing,
        };
        *count += 1;
        *count == 1 || count.is_multiple_of(200)
    }
}
