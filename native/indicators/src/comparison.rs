//! Level and transition rules for the browser and server scanners.
#[derive(Clone, Copy, Debug)]
pub enum Comparison {
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Equal,
    CrossAbove,
    CrossBelow,
    Reach,
    Fall,
    EnterEqual,
    RiseEqual,
    FallEqual,
}

impl Comparison {
    pub fn parse(operator: &str) -> Option<Self> {
        Some(match operator {
            "gt" => Self::Greater,
            "gte" => Self::GreaterOrEqual,
            "lt" => Self::Less,
            "lte" => Self::LessOrEqual,
            "eq" => Self::Equal,
            "cross_above" => Self::CrossAbove,
            "cross_below" => Self::CrossBelow,
            "reach" => Self::Reach,
            "fall" => Self::Fall,
            "enter_eq" => Self::EnterEqual,
            "rise_eq" => Self::RiseEqual,
            "fall_eq" => Self::FallEqual,
            _ => return None,
        })
    }

    pub fn evaluate(
        &self,
        current: Option<(f64, f64)>,
        previous: Option<(f64, f64)>,
    ) -> Option<bool> {
        let (left, right) = current?;
        Some(match self {
            Self::Greater => left > right,
            Self::GreaterOrEqual => left >= right,
            Self::Less => left < right,
            Self::LessOrEqual => left <= right,
            Self::Equal => left == right,
            transition => {
                let (prior_left, prior_right) = previous?;
                match transition {
                    Self::CrossAbove => prior_left <= prior_right && left > right,
                    Self::CrossBelow => prior_left >= prior_right && left < right,
                    Self::Reach => prior_left < prior_right && left >= right,
                    Self::Fall => prior_left > prior_right && left <= right,
                    Self::EnterEqual => prior_left != prior_right && left == right,
                    Self::RiseEqual => prior_left < prior_right && left == right,
                    Self::FallEqual => prior_left > prior_right && left == right,
                    _ => unreachable!("level comparisons do not need a previous pair"),
                }
            }
        })
    }
}
