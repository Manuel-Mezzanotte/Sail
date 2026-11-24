//! Rectangles as `[x, y, width, height]`, for the parts of the window that
//! are not under a page.

/// What is left of `rect` once every hole is cut out of it: up to four
/// pieces per hole, around it, none of them empty.
pub fn subtract(rect: [f64; 4], holes: &[[f64; 4]]) -> Vec<[f64; 4]> {
    let mut pieces = vec![rect];
    for hole in holes {
        pieces = pieces.into_iter().flat_map(|piece| cut(piece, *hole)).collect();
    }
    pieces
}

fn cut(piece: [f64; 4], hole: [f64; 4]) -> Vec<[f64; 4]> {
    let [x, y, width, height] = piece;
    let (right, top) = (x + width, y + height);
    let left_edge = hole[0].max(x);
    let right_edge = (hole[0] + hole[2]).min(right);
    let bottom_edge = hole[1].max(y);
    let top_edge = (hole[1] + hole[3]).min(top);
    if left_edge >= right_edge || bottom_edge >= top_edge {
        return vec![piece];
    }
    let pieces = [
        // The full-width bands below and above the hole, then the sides.
        [x, y, width, bottom_edge - y],
        [x, top_edge, width, top - top_edge],
        [x, bottom_edge, left_edge - x, top_edge - bottom_edge],
        [right_edge, bottom_edge, right - right_edge, top_edge - bottom_edge],
    ];
    pieces.into_iter().filter(|piece| piece[2] > 0. && piece[3] > 0.).collect()
}

#[cfg(test)]
mod tests {
    use super::subtract;

    fn area(pieces: &[[f64; 4]]) -> f64 {
        pieces.iter().map(|piece| piece[2] * piece[3]).sum()
    }

    #[test]
    fn a_page_inside_the_window_leaves_the_frame_around_it() {
        let pieces = subtract([0., 0., 100., 100.], &[[20., 10., 70., 80.]]);
        assert_eq!(pieces.len(), 4);
        assert_eq!(area(&pieces), 100. * 100. - 70. * 80.);
    }

    #[test]
    fn a_page_at_the_edge_or_outside_cuts_only_what_it_covers() {
        // The page reaches the right and bottom edges: two pieces left.
        let pieces = subtract([0., 0., 100., 100.], &[[30., 0., 70., 90.]]);
        assert_eq!(pieces, vec![[0., 90., 100., 10.], [0., 0., 30., 90.]]);
        assert_eq!(subtract([0., 0., 10., 10.], &[[20., 20., 5., 5.]]), vec![[0., 0., 10., 10.]]);
        assert!(subtract([0., 0., 10., 10.], &[[0., 0., 10., 10.]]).is_empty());
    }
}
