//! Pick render lanes from the work in this block. Slot order within a lane
//! has no effect on summation, which follows the engine's connection order.
pub(super) fn assign<const V: usize>(
    track: &[Option<usize>; V],
    cost: &[u16; V],
    available_jobs: usize,
    groups: &mut [usize; V],
    sizes: &mut [usize],
) -> usize {
    let mut counts = [0usize; super::instrument::INPUT_BUSES + 1];
    let mut total_cost = 0usize;
    let mut voices = 0usize;
    for (slot, route) in track.iter().enumerate() {
        if let Some(route) = route {
            counts[*route] += 1;
            total_cost += usize::from(cost[slot].max(1));
            voices += 1;
        }
    }
    let routes = counts.iter().filter(|&&count| count != 0).count();
    // Keep little chords inline. Separate sounding tracks already provide
    // natural lanes; extra lanes pay for themselves as the voice count grows.
    let limit = available_jobs.min(V).min(sizes.len());
    let work_lanes = (total_cost / 96).max(voices / 16);
    let lanes = limit.min(voices).min(routes.max(work_lanes));
    if lanes < 2 || (voices < 8 && total_cost < 96) {
        return 0;
    }
    sizes[..lanes].fill(0);
    let mut load = [0usize; V];
    // Assign the most expensive voices first. Logarithmic cost buckets keep
    // planning bounded and distribute unlike patches even on the same track.
    let mut buckets = [None; u16::BITS as usize];
    let mut next = [None; V];
    for slot in (0..V).rev().filter(|&s| track[s].is_some()) {
        let bucket = cost[slot].max(1).ilog2() as usize;
        next[slot] = buckets[bucket];
        buckets[bucket] = Some(slot);
    }
    for mut head in buckets.into_iter().rev() {
        while let Some(slot) = head {
            let lane = (0..lanes).min_by_key(|&lane| load[lane]).unwrap();
            groups[slot] = lane;
            sizes[lane] += 1;
            load[lane] += usize::from(cost[slot].max(1));
            head = next[slot];
        }
    }
    lanes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_lopsided_tracks_spread_cost_instead_of_assigning_one_lane_to_each_track() {
        let mut tracks = [Some(0); 64];
        tracks[63] = Some(1);
        let mut costs = [1; 64];
        costs[63] = 12;
        let mut groups = [0; 64];
        let mut sizes = [0; 8];
        let n = assign(&tracks, &costs, 4, &mut groups, &mut sizes);
        assert_eq!(n, 4);
        assert_eq!(sizes[..n].iter().sum::<usize>(), 64);
        let mut loads = [0; 4];
        for (slot, group) in groups.into_iter().enumerate() {
            loads[group] += costs[slot];
        }
        assert!(loads.iter().max().unwrap() - loads.iter().min().unwrap() <= 1);
    }
}
