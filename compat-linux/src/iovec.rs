use crate::abi::{EFAULT, EINVAL};

pub fn gather(
    count: usize,
    out: &mut [u8],
    mut vector: impl FnMut(usize) -> Result<(u64, usize), u32>,
    mut copy: impl FnMut(u64, usize, &mut [u8]) -> Result<(), u32>,
) -> Result<usize, u32> {
    if count > 1024 {
        return Err(EINVAL);
    }
    let mut total = 0usize;
    let mut used = 0;
    for index in 0..count {
        let (base, length) = vector(index)?;
        total = total
            .checked_add(length)
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(EINVAL)?;
        if length == 0 {
            continue;
        }
        base.checked_add((length - 1) as u64).ok_or(EFAULT)?;
        let chunk = length.min(out.len() - used);
        copy(base, length, &mut out[used..used + chunk])?;
        used += chunk;
    }
    Ok(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gathered_prefix_preserves_order_and_checks_trailing_vectors() {
        let mut output = [0; 4];
        let mut checked = 0;
        let count = gather(
            5,
            &mut output,
            |index| Ok([(0, 0), (1, 1), (2, 2), (3, 8), (4, 1)][index]),
            |base, _, prefix| {
                checked += 1;
                prefix.fill(base as u8);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!((count, checked, output), (4, 4, [1, 2, 2, 3]));
        assert_eq!(
            gather(
                2,
                &mut output,
                |index| Ok((1, if index == 0 { isize::MAX as usize } else { 1 })),
                |_, _, _| Ok(())
            ),
            Err(EINVAL)
        );
        assert_eq!(
            gather(
                2,
                &mut output,
                |index| if index == 0 { Ok((1, 4)) } else { Err(EFAULT) },
                |_, _, _| Ok(())
            ),
            Err(EFAULT)
        );
    }

    #[test]
    fn empty_invalid_and_overflowing_vectors() {
        let mut output = [0; 1];
        assert_eq!(
            gather(0, &mut output, |_| unreachable!(), |_, _, _| unreachable!()),
            Ok(0)
        );
        assert_eq!(
            gather(1, &mut output, |_| Ok((0, 0)), |_, _, _| unreachable!()),
            Ok(0)
        );
        assert_eq!(
            gather(
                1025,
                &mut output,
                |_| unreachable!(),
                |_, _, _| unreachable!()
            ),
            Err(EINVAL)
        );
        assert_eq!(
            gather(
                1,
                &mut output,
                |_| Ok((u64::MAX, 2)),
                |_, _, _| unreachable!()
            ),
            Err(EFAULT)
        );
    }
}
