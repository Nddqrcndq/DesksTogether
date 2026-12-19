use crate::net::protocol::ScreenNodeDto;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEdge {
    Left,
    Right,
    Top,
    Bottom,
}

pub fn find_neighbor<'a>(
    nodes: &'a [ScreenNodeDto],
    edge: ScreenEdge,
) -> Option<&'a ScreenNodeDto> {
    let self_node = nodes.iter().find(|n| n.is_self)?;
    let card_w = 200.0;
    let card_h = 120.0;
    let tol = 30.0;

    nodes.iter().filter(|n| !n.is_self).find(|other| match edge {
        ScreenEdge::Right => {
            (other.grid_x - (self_node.grid_x + card_w)).abs() <= tol
                && (other.grid_y - self_node.grid_y).abs() <= card_h
        }
        ScreenEdge::Left => {
            ((other.grid_x + card_w) - self_node.grid_x).abs() <= tol
                && (other.grid_y - self_node.grid_y).abs() <= card_h
        }
        ScreenEdge::Bottom => {
            (other.grid_y - (self_node.grid_y + card_h)).abs() <= tol
                && (other.grid_x - self_node.grid_x).abs() <= card_w
        }
        ScreenEdge::Top => {
            ((other.grid_y + card_h) - self_node.grid_y).abs() <= tol
                && (other.grid_x - self_node.grid_x).abs() <= card_w
        }
    })
}
