use super::{HEIGHT, WIDTH, index};
use std::{sync::OnceLock, thread};

// Coastal cities and small islands can fall outside the coarse land mask.
const CITIES: &[[f64; 2]] = &[
    [-122.42, 37.77], // San Francisco
    [-118.24, 34.05], // Los Angeles
    [-99.13, 19.43],  // Mexico City
    [-87.63, 41.88],  // Chicago
    [-79.38, 43.65],  // Toronto
    [-74.01, 40.71],  // New York
    [-74.07, 4.71],   // Bogotá
    [-77.04, -12.05], // Lima
    [-46.63, -23.55], // São Paulo
    [-58.38, -34.60], // Buenos Aires
    [-0.13, 51.51],   // London
    [-3.70, 40.42],   // Madrid
    [2.35, 48.86],    // Paris
    [13.41, 52.52],   // Berlin
    [37.62, 55.75],   // Moscow
    [28.98, 41.01],   // Istanbul
    [3.39, 6.52],     // Lagos
    [31.24, 30.04],   // Cairo
    [36.82, -1.29],   // Nairobi
    [28.05, -26.20],  // Johannesburg
    [55.27, 25.20],   // Dubai
    [72.88, 19.08],   // Mumbai
    [77.21, 28.61],   // Delhi
    [90.41, 23.81],   // Dhaka
    [100.50, 13.76],  // Bangkok
    [103.82, 1.35],   // Singapore
    [106.85, -6.21],  // Jakarta
    [120.98, 14.60],  // Manila
    [114.17, 22.32],  // Hong Kong
    [121.47, 31.23],  // Shanghai
    [116.41, 39.90],  // Beijing
    [126.98, 37.57],  // Seoul
    [139.69, 35.68],  // Tokyo
    [151.21, -33.87], // Sydney
    [174.76, -36.85], // Auckland
];

fn land() -> &'static [[i16; 2]] {
    static CELLS: OnceLock<Vec<[i16; 2]>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let mut cells = Vec::new();
        for row in include_str!("../scene/land.txt").lines() {
            let mut fields = row.split_whitespace().map(|s| s.parse::<i16>().unwrap());
            let lat = fields.next().unwrap();
            // Approximate spherical cell area while retaining every polar cell.
            let weight = (8.0 * f64::from(lat).to_radians().cos()).round().max(1.0) as usize;
            while let Some(start) = fields.next() {
                for lon in start..fields.next().unwrap() {
                    cells.extend(std::iter::repeat_n([lon, lat], weight));
                }
            }
        }
        cells
    })
}

// SplitMix64 finalizer. No stream state depends on worker count or ID order.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn sample(id: u32, seed: u32, cells: &[[i16; 2]]) -> [f64; 2] {
    let key = (u64::from(seed) << 32) | u64::from(id);
    let choice = mix(key.wrapping_add(0x9e37_79b9_7f4a_7c15));
    let jitter = mix(key.wrapping_add(0x3c6e_f372_fe94_f82a));
    let x = f64::from(jitter as u32) / 4294967296.0;
    let y = (jitter >> 32) as f64 / 4294967296.0;
    let selector = choice >> 32;
    if choice & 3 == 0 {
        // Differences of uniforms concentrate a quarter of points near city centers.
        let [lon, lat] = CITIES[((selector * CITIES.len() as u64) >> 32) as usize];
        let u = ((choice >> 2) & 0x7fff) as f64 / 32768.0;
        let v = ((choice >> 17) & 0x7fff) as f64 / 32768.0;
        return [lon + (x - u) * 0.4, lat + (y - v) * 0.4];
    }
    let [lon, lat] = cells[((selector * cells.len() as u64) >> 32) as usize];
    [f64::from(lon) + x, f64::from(lat) + y - 0.5]
}

pub fn point(id: u32, seed: u32) -> [f64; 2] {
    sample(id, seed, land())
}

pub fn generate(count: u32, seed: u32) -> Vec<u32> {
    // Each worker owns 8 MiB. Avoid allocating extra grids for small requests.
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(16)
        .min(count.div_ceil(1_000_000).max(1) as usize);
    let cells = land();
    let boundary = |i: usize| (u64::from(count) * i as u64 / workers as u64) as u32;
    let histogram = |i| {
        let mut bins = vec![0u32; WIDTH * HEIGHT];
        for id in boundary(i)..boundary(i + 1) {
            let [lon, lat] = sample(id, seed, cells);
            bins[index(lon, lat)] += 1;
        }
        bins
    };
    thread::scope(|scope| {
        let handles: Vec<_> = (1..workers)
            .map(|i| scope.spawn(move || histogram(i)))
            .collect();
        let mut bins = histogram(0);
        for handle in handles {
            let local = handle.join().unwrap();
            for (total, value) in bins.iter_mut().zip(local) {
                *total += value;
            }
        }
        bins
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_repeatable_across_the_full_range() {
        for id in [0, 1, 999_999_999, 3_999_999_999, u32::MAX] {
            let p = point(id, 42);
            assert_ne!(p, point(id, 43));
            assert_eq!(p, point(id, 42));
        }
    }

    #[test]
    fn every_position_is_in_bounds_and_counted_once() {
        let count = 1_000_003;
        let mut bins = generate(count, 7);
        assert_eq!(bins.len(), WIDTH * HEIGHT);
        assert_eq!(bins.iter().sum::<u32>(), count);
        for id in 0..count {
            let [lon, lat] = point(id, 7);
            assert!((-180.0..180.0).contains(&lon));
            assert!((-90.0..90.0).contains(&lat));
            bins[index(lon, lat)] -= 1;
        }
        assert!(bins.iter().all(|&n| n == 0));
    }
}
