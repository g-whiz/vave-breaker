//! Loops over samples that jump once for every four of them, because a jump takes as long
//! as three multiplications.

/// Calls `put` with each sample.
#[inline]
pub(crate) fn each(samples: &mut [f32], mut put: impl FnMut(&mut f32)) {
    let (groups, rest) = samples.as_chunks_mut::<4>();
    for [first, second, third, fourth] in groups {
        put(first);
        put(second);
        put(third);
        put(fourth);
    }
    for sample in rest {
        put(sample);
    }
}

/// Calls `put` with each sample, and jumps once for every two of them. This suits a loop with
/// so many values that a longer one would run out of registers.
#[inline]
pub(crate) fn each_in_pairs(samples: &mut [f32], mut put: impl FnMut(&mut f32)) {
    let (pairs, rest) = samples.as_chunks_mut::<2>();
    for [first, second] in pairs {
        put(first);
        put(second);
    }
    for sample in rest {
        put(sample);
    }
}

/// Calls `put` with both samples of each frame, up to the end of the shorter channel.
#[inline]
pub(crate) fn each_frame(
    left: &mut [f32],
    right: &mut [f32],
    mut put: impl FnMut(&mut f32, &mut f32),
) {
    let frames = left.len().min(right.len());
    let (lefts, left) = left[..frames].as_chunks_mut::<4>();
    let (rights, right) = right[..frames].as_chunks_mut::<4>();
    for ([a, b, c, d], [e, f, g, h]) in lefts.iter_mut().zip(rights) {
        put(a, e);
        put(b, f);
        put(c, g);
        put(d, h);
    }
    for (left, right) in left.iter_mut().zip(right) {
        put(left, right);
    }
}

/// Calls `put` with each sample of `output` and the one of `input`, up to the end of the
/// shorter one.
#[inline]
pub(crate) fn each_with(output: &mut [f32], input: &[f32], mut put: impl FnMut(&mut f32, f32)) {
    let frames = output.len().min(input.len());
    let (groups, rest) = output[..frames].as_chunks_mut::<4>();
    let (inputs, input) = input[..frames].as_chunks::<4>();
    for ([first, second, third, fourth], [a, b, c, d]) in groups.iter_mut().zip(inputs) {
        put(first, *a);
        put(second, *b);
        put(third, *c);
        put(fourth, *d);
    }
    for (sample, input) in rest.iter_mut().zip(input) {
        put(sample, *input);
    }
}
