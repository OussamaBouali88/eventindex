use crate::types::*;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use std::collections::{HashMap, VecDeque};

/// Quote validation result
#[derive(Debug, Clone)]
pub struct QuoteValidation {
    pub quote_id: QuoteId,
    pub valid: bool,
    pub errors: Vec<QuoteValidationError>,
    pub warnings: Vec<String>,
}

impl QuoteValidation {
    pub fn ok(quote_id: QuoteId) -> Self {
        Self {
            quote_id,
            valid: true,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn failed(quote_id: QuoteId, errors: Vec<QuoteValidationError>) -> Self {
        Self {
            quote_id,
            valid: false,
            errors,
            warnings: Vec::new(),
        }
    }

    pub fn with_warning(mut self, warning: String) -> Self {
        self.warnings.push(warning);
        self
    }
}

/// Quote validation error types
#[derive(Debug, Clone)]
pub enum QuoteValidationError {
    /// Spread too narrow
    SpreadTooNarrow { actual: f64, minimum: f64 },
    /// Spread too wide
    SpreadTooWide { actual: f64, maximum: f64 },
    /// Quantity too small
    QuantityTooSmall { actual: u64, minimum: u64 },
    /// Invalid price (outside valid range)
    InvalidPrice { price: f64, reason: String },
    /// Quote not two-sided when required
    NotTwoSided,
    /// Crossed market (bid >= ask)
    CrossedMarket { bid: f64, ask: f64 },
    /// Would exceed inventory limits
    ExceedsInventoryLimits {
        field: String,
        current: f64,
        limit: f64,
    },
    /// Price too far from market
    PriceTooFarFromMarket {
        deviation_pct: f64,
        max_allowed: f64,
    },
}

impl std::fmt::Display for QuoteValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SpreadTooNarrow { actual, minimum } => {
                write!(f, "Spread {:.2}% is below minimum {:.2}%", actual, minimum)
            }
            Self::SpreadTooWide { actual, maximum } => {
                write!(f, "Spread {:.2}% exceeds maximum {:.2}%", actual, maximum)
            }
            Self::QuantityTooSmall { actual, minimum } => {
                write!(f, "Quantity {} is below minimum {}", actual, minimum)
            }
            Self::InvalidPrice { price, reason } => {
                write!(f, "Invalid price {}: {}", price, reason)
            }
            Self::NotTwoSided => write!(f, "Quote must be two-sided"),
            Self::CrossedMarket { bid, ask } => {
                write!(f, "Crossed market: bid {} >= ask {}", bid, ask)
            }
            Self::ExceedsInventoryLimits {
                field,
                current,
                limit,
            } => write!(f, "Would exceed {} limit: {} vs {}", field, current, limit),
            Self::PriceTooFarFromMarket {
                deviation_pct,
                max_allowed,
            } => write!(
                f,
                "Price deviates {:.1}% from market, max {:.1}%",
                deviation_pct, max_allowed
            ),
        }
    }
}

/// Quote validator for enforcing quote bands and rules
pub struct QuoteValidator {
    /// Quote band rules
    bands: QuoteBands,
    /// Maximum deviation from reference price
    max_price_deviation_pct: f64,
    /// Whether two-sided quotes are required
    require_two_sided: bool,
}

impl QuoteValidator {
    pub fn new(bands: QuoteBands) -> Self {
        Self {
            bands,
            max_price_deviation_pct: 20.0, // 20% max deviation from market
            require_two_sided: true,
        }
    }

    pub fn with_max_deviation(mut self, pct: f64) -> Self {
        self.max_price_deviation_pct = pct;
        self
    }

    pub fn with_two_sided_required(mut self, required: bool) -> Self {
        self.require_two_sided = required;
        self
    }

    /// Validate a single quote
    pub fn validate_quote(&self, quote: &Quote, reference_price: Option<f64>) -> QuoteValidation {
        let mut errors = Vec::new();
        let warnings = Vec::new();

        // Check two-sided requirement
        if self.require_two_sided && !quote.is_two_sided() {
            errors.push(QuoteValidationError::NotTwoSided);
        }

        // Validate prices if present
        if let (Some(bid), Some(ask)) = (quote.bid_price, quote.ask_price) {
            // Check for crossed market
            if bid >= ask {
                errors.push(QuoteValidationError::CrossedMarket { bid, ask });
            }

            // Check price ranges
            if !(0.0..=1.0).contains(&bid) {
                errors.push(QuoteValidationError::InvalidPrice {
                    price: bid,
                    reason: "Bid must be between 0 and 1".to_string(),
                });
            }
            if !(0.0..=1.0).contains(&ask) {
                errors.push(QuoteValidationError::InvalidPrice {
                    price: ask,
                    reason: "Ask must be between 0 and 1".to_string(),
                });
            }

            // Check spread
            if bid > 0.0 && ask > 0.0 {
                let mid = (bid + ask) / 2.0;
                let spread_pct = (ask - bid) / mid * 100.0;

                if spread_pct < self.bands.min_spread_pct {
                    errors.push(QuoteValidationError::SpreadTooNarrow {
                        actual: spread_pct,
                        minimum: self.bands.min_spread_pct,
                    });
                }
                if spread_pct > self.bands.max_spread_pct {
                    errors.push(QuoteValidationError::SpreadTooWide {
                        actual: spread_pct,
                        maximum: self.bands.max_spread_pct,
                    });
                }

                // Check deviation from reference price
                if let Some(ref_price) = reference_price {
                    let deviation = ((mid - ref_price) / ref_price * 100.0).abs();
                    if deviation > self.max_price_deviation_pct {
                        errors.push(QuoteValidationError::PriceTooFarFromMarket {
                            deviation_pct: deviation,
                            max_allowed: self.max_price_deviation_pct,
                        });
                    }
                }
            }
        }

        // Validate quantities
        if let Some(bid_qty) = quote.bid_quantity {
            if bid_qty < self.bands.min_quantity {
                errors.push(QuoteValidationError::QuantityTooSmall {
                    actual: bid_qty,
                    minimum: self.bands.min_quantity,
                });
            }
        }
        if let Some(ask_qty) = quote.ask_quantity {
            if ask_qty < self.bands.min_quantity {
                errors.push(QuoteValidationError::QuantityTooSmall {
                    actual: ask_qty,
                    minimum: self.bands.min_quantity,
                });
            }
        }

        if errors.is_empty() {
            let mut validation = QuoteValidation::ok(quote.quote_id.clone());
            for w in warnings {
                validation = validation.with_warning(w);
            }
            validation
        } else {
            QuoteValidation::failed(quote.quote_id.clone(), errors)
        }
    }

    /// Validate a quote response
    pub fn validate_response(
        &self,
        response: &MakerQuoteResponse,
        reference_prices: &HashMap<IntervalRange, f64>,
    ) -> Vec<QuoteValidation> {
        response
            .quotes
            .iter()
            .map(|quote| {
                let ref_price = match &quote.quote_target {
                    QuoteTarget::Interval(interval) => reference_prices.get(interval).copied(),
                    QuoteTarget::EdgeStrike(_) => None,
                };
                self.validate_quote(quote, ref_price)
            })
            .collect()
    }
}

/// Inventory monitor for tracking and enforcing limits
pub struct InventoryMonitor {
    /// Current inventory state per maker
    inventories: HashMap<MakerId, InventoryState>,
    /// Limits per maker
    limits: HashMap<MakerId, InventoryLimits>,
    /// Default limits
    default_limits: InventoryLimits,
}

impl InventoryMonitor {
    pub fn new() -> Self {
        Self {
            inventories: HashMap::new(),
            limits: HashMap::new(),
            default_limits: InventoryLimits::default(),
        }
    }

    /// Set limits for a maker
    pub fn set_limits(&mut self, maker_id: &str, limits: InventoryLimits) {
        self.limits.insert(maker_id.to_string(), limits);
    }

    /// Update inventory for a maker
    pub fn update_inventory(&mut self, maker_id: &str, inventory: InventoryState) {
        self.inventories.insert(maker_id.to_string(), inventory);
    }

    /// Get current inventory for a maker
    pub fn get_inventory(&self, maker_id: &str) -> Option<&InventoryState> {
        self.inventories.get(maker_id)
    }

    /// Check if a trade would exceed limits
    pub fn check_trade(
        &self,
        maker_id: &str,
        interval: &IntervalRange,
        quantity: i64,
        notional: f64,
    ) -> Result<(), QuoteValidationError> {
        let limits = self.limits.get(maker_id).unwrap_or(&self.default_limits);
        let inventory = self.inventories.get(maker_id);

        let current_position = inventory
            .and_then(|inv| inv.interval_positions.get(interval))
            .copied()
            .unwrap_or(0);

        let new_position = current_position + quantity;

        // Check per-interval limit
        if new_position.unsigned_abs() > limits.max_per_interval {
            return Err(QuoteValidationError::ExceedsInventoryLimits {
                field: "per_interval_position".to_string(),
                current: new_position as f64,
                limit: limits.max_per_interval as f64,
            });
        }

        // Check total position
        let current_total: i64 = inventory
            .map(|inv| inv.total_interval_position())
            .unwrap_or(0);
        let new_total = current_total + quantity;

        if new_total.unsigned_abs() > limits.max_total_position {
            return Err(QuoteValidationError::ExceedsInventoryLimits {
                field: "total_position".to_string(),
                current: new_total as f64,
                limit: limits.max_total_position as f64,
            });
        }

        // Check notional
        let current_notional = inventory.map(|inv| inv.total_notional).unwrap_or(0.0);
        let new_notional = current_notional + notional;

        if new_notional.abs() > limits.max_notional {
            return Err(QuoteValidationError::ExceedsInventoryLimits {
                field: "notional".to_string(),
                current: new_notional,
                limit: limits.max_notional,
            });
        }

        Ok(())
    }

    /// Get all makers that are near their limits
    pub fn makers_near_limits(&self, threshold_pct: f64) -> Vec<(MakerId, String)> {
        let mut warnings = Vec::new();

        for (maker_id, inventory) in &self.inventories {
            let limits = self.limits.get(maker_id).unwrap_or(&self.default_limits);

            let position_pct = inventory.total_interval_position().unsigned_abs() as f64
                / limits.max_total_position as f64
                * 100.0;
            if position_pct >= threshold_pct {
                warnings.push((
                    maker_id.clone(),
                    format!("Position at {:.1}% of limit", position_pct),
                ));
            }

            let notional_pct = inventory.total_notional.abs() / limits.max_notional * 100.0;
            if notional_pct >= threshold_pct {
                warnings.push((
                    maker_id.clone(),
                    format!("Notional at {:.1}% of limit", notional_pct),
                ));
            }
        }

        warnings
    }
}

impl Default for InventoryMonitor {
    fn default() -> Self {
        Self::new()
    }
}

/// Market surveillance for detecting manipulative behavior
pub struct MarketSurveillance {
    /// Recent quotes per maker for pattern detection
    quote_history: HashMap<MakerId, VecDeque<QuoteRecord>>,
    /// Recent trades for wash trade detection
    trade_history: VecDeque<TradeRecord>,
    /// Maximum history size
    max_history: usize,
    /// Thresholds for alerts
    thresholds: SurveillanceThresholds,
}

/// Record of a quote for surveillance
#[derive(Debug, Clone)]
struct QuoteRecord {
    quote: Quote,
    timestamp: DateTime<Utc>,
    was_cancelled: bool,
    time_to_cancel_ms: Option<u64>,
}

/// Record of a trade for surveillance
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct TradeRecord {
    buyer_id: String,
    seller_id: String,
    price: f64,
    quantity: u64,
    timestamp: DateTime<Utc>,
}

/// Thresholds for surveillance alerts
#[derive(Debug, Clone)]
pub struct SurveillanceThresholds {
    /// Minimum quote lifetime before cancellation is suspicious (ms)
    pub min_quote_lifetime_ms: u64,
    /// Look-back window for spoofing detection (minutes)
    pub spoofing_window_mins: i64,
    /// Maximum quick-cancel percentage before a spoofing alert (percent)
    pub max_spoofing_cancel_rate_pct: f64,
    /// Minimum number of quick cancellations before a spoofing alert
    pub min_spoofing_quick_cancels: usize,
    /// Quote-to-trade ratio threshold for spoofing detection
    pub quote_to_trade_ratio: f64,
    /// Time window for wash trade detection (seconds)
    pub wash_trade_window_secs: i64,
    /// Maximum self-trade percentage before alert
    pub max_self_trade_pct: f64,
    /// Minimum number of self-trades before a wash-trade alert
    pub min_wash_trade_self_trades: usize,
    /// Look-back window for excessive quoting detection (minutes)
    pub excessive_quoting_window_mins: i64,
    /// Maximum quotes without trades before an excessive-quoting alert
    pub max_quotes_without_trades: usize,
    /// Layering detection - number of price levels.
    /// No layering check is implemented yet; this field is currently unused.
    pub layering_levels: usize,
}

impl Default for SurveillanceThresholds {
    fn default() -> Self {
        Self {
            min_quote_lifetime_ms: 100,         // 100ms minimum
            spoofing_window_mins: 5,            // 5 minute look-back
            max_spoofing_cancel_rate_pct: 50.0, // 50% quick cancels
            min_spoofing_quick_cancels: 10,     // at least 10 quick cancels
            quote_to_trade_ratio: 50.0,         // 50 quotes per trade is suspicious
            wash_trade_window_secs: 60,         // 1 minute window
            max_self_trade_pct: 5.0,            // 5% self-trading threshold
            min_wash_trade_self_trades: 3,      // at least 3 self-trades
            excessive_quoting_window_mins: 5,   // 5 minute look-back
            max_quotes_without_trades: 100,     // more than 100 quotes with no trades
            layering_levels: 5,                 // 5 levels of layering
        }
    }
}

/// Surveillance alert
#[derive(Debug, Clone)]
pub struct SurveillanceAlert {
    pub alert_type: AlertType,
    pub maker_id: MakerId,
    pub severity: AlertSeverity,
    pub description: String,
    pub timestamp: DateTime<Utc>,
    pub evidence: serde_json::Value,
}

/// Types of surveillance alerts
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertType {
    /// Quotes cancelled very quickly (potential spoofing)
    SpoofingDetected,
    /// Multiple orders at different price levels (layering).
    /// No layering check is implemented yet; this alert is never produced.
    LayeringDetected,
    /// Trading with self (wash trading)
    WashTradeDetected,
    /// Excessive quote-to-trade ratio
    ExcessiveQuoting,
    /// Unusual trading pattern
    UnusualPattern,
}

/// Alert severity
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl MarketSurveillance {
    pub fn new(thresholds: SurveillanceThresholds) -> Self {
        Self {
            quote_history: HashMap::new(),
            trade_history: VecDeque::new(),
            max_history: 10000,
            thresholds,
        }
    }

    /// Record a new quote
    pub fn record_quote(&mut self, maker_id: &str, quote: Quote) {
        let record = QuoteRecord {
            quote,
            timestamp: Utc::now(),
            was_cancelled: false,
            time_to_cancel_ms: None,
        };

        let history = self.quote_history.entry(maker_id.to_string()).or_default();

        history.push_back(record);

        // Trim history
        while history.len() > self.max_history {
            history.pop_front();
        }
    }

    /// Record a quote cancellation
    pub fn record_cancellation(&mut self, maker_id: &str, quote_id: &str) {
        if let Some(history) = self.quote_history.get_mut(maker_id) {
            for record in history.iter_mut().rev() {
                if record.quote.quote_id == quote_id {
                    record.was_cancelled = true;
                    let elapsed = (Utc::now() - record.timestamp).num_milliseconds();
                    record.time_to_cancel_ms = Some(elapsed.max(0) as u64);
                    break;
                }
            }
        }
    }

    /// Record a trade
    pub fn record_trade(&mut self, buyer_id: &str, seller_id: &str, price: f64, quantity: u64) {
        let record = TradeRecord {
            buyer_id: buyer_id.to_string(),
            seller_id: seller_id.to_string(),
            price,
            quantity,
            timestamp: Utc::now(),
        };

        self.trade_history.push_back(record);

        while self.trade_history.len() > self.max_history {
            self.trade_history.pop_front();
        }
    }

    /// Run surveillance checks and return any alerts
    pub fn check_for_alerts(&self, maker_id: &str) -> Vec<SurveillanceAlert> {
        let mut alerts = Vec::new();

        // Check for spoofing
        if let Some(alert) = self.check_spoofing(maker_id) {
            alerts.push(alert);
        }

        // Check for wash trading
        if let Some(alert) = self.check_wash_trades(maker_id) {
            alerts.push(alert);
        }

        // Check for excessive quoting
        if let Some(alert) = self.check_excessive_quoting(maker_id) {
            alerts.push(alert);
        }

        alerts
    }

    /// Check for spoofing behavior
    fn check_spoofing(&self, maker_id: &str) -> Option<SurveillanceAlert> {
        let history = self.quote_history.get(maker_id)?;

        let recent_quotes: Vec<_> = history
            .iter()
            .filter(|r| {
                r.timestamp > Utc::now() - Duration::minutes(self.thresholds.spoofing_window_mins)
            })
            .collect();

        if recent_quotes.is_empty() {
            return None;
        }

        // Count quick cancellations
        let quick_cancels: Vec<_> = recent_quotes
            .iter()
            .filter(|r| {
                r.was_cancelled
                    && r.time_to_cancel_ms
                        .map(|t| t < self.thresholds.min_quote_lifetime_ms)
                        .unwrap_or(false)
            })
            .collect();

        let cancel_rate = quick_cancels.len() as f64 / recent_quotes.len() as f64 * 100.0;

        if cancel_rate > self.thresholds.max_spoofing_cancel_rate_pct
            && quick_cancels.len() >= self.thresholds.min_spoofing_quick_cancels
        {
            return Some(SurveillanceAlert {
                alert_type: AlertType::SpoofingDetected,
                maker_id: maker_id.to_string(),
                severity: AlertSeverity::High,
                description: format!(
                    "{:.1}% of quotes cancelled within {}ms",
                    cancel_rate, self.thresholds.min_quote_lifetime_ms
                ),
                timestamp: Utc::now(),
                evidence: serde_json::json!({
                    "quick_cancel_count": quick_cancels.len(),
                    "total_quotes": recent_quotes.len(),
                    "cancel_rate_pct": cancel_rate
                }),
            });
        }

        None
    }

    /// Check for wash trading
    fn check_wash_trades(&self, maker_id: &str) -> Option<SurveillanceAlert> {
        let cutoff = Utc::now() - Duration::seconds(self.thresholds.wash_trade_window_secs);

        let recent_trades: Vec<_> = self
            .trade_history
            .iter()
            .filter(|t| t.timestamp > cutoff)
            .collect();

        if recent_trades.is_empty() {
            return None;
        }

        // Count self-trades
        let self_trades: Vec<_> = recent_trades
            .iter()
            .filter(|t| t.buyer_id == maker_id && t.seller_id == maker_id)
            .collect();

        let maker_trades: Vec<_> = recent_trades
            .iter()
            .filter(|t| t.buyer_id == maker_id || t.seller_id == maker_id)
            .collect();

        if maker_trades.is_empty() {
            return None;
        }

        let self_trade_pct = self_trades.len() as f64 / maker_trades.len() as f64 * 100.0;

        if self_trade_pct > self.thresholds.max_self_trade_pct
            && self_trades.len() >= self.thresholds.min_wash_trade_self_trades
        {
            return Some(SurveillanceAlert {
                alert_type: AlertType::WashTradeDetected,
                maker_id: maker_id.to_string(),
                severity: AlertSeverity::Critical,
                description: format!(
                    "{:.1}% self-trading detected ({} of {} trades)",
                    self_trade_pct,
                    self_trades.len(),
                    maker_trades.len()
                ),
                timestamp: Utc::now(),
                evidence: serde_json::json!({
                    "self_trade_count": self_trades.len(),
                    "total_maker_trades": maker_trades.len(),
                    "self_trade_pct": self_trade_pct
                }),
            });
        }

        None
    }

    /// Check for excessive quoting
    fn check_excessive_quoting(&self, maker_id: &str) -> Option<SurveillanceAlert> {
        let history = self.quote_history.get(maker_id)?;
        let cutoff = Utc::now() - Duration::minutes(self.thresholds.excessive_quoting_window_mins);

        let recent_quotes = history.iter().filter(|r| r.timestamp > cutoff).count();

        let recent_trades = self
            .trade_history
            .iter()
            .filter(|t| t.timestamp > cutoff && (t.buyer_id == maker_id || t.seller_id == maker_id))
            .count();

        if recent_trades == 0 && recent_quotes > self.thresholds.max_quotes_without_trades {
            return Some(SurveillanceAlert {
                alert_type: AlertType::ExcessiveQuoting,
                maker_id: maker_id.to_string(),
                severity: AlertSeverity::Medium,
                description: format!(
                    "{} quotes with 0 trades in {} minutes",
                    recent_quotes, self.thresholds.excessive_quoting_window_mins
                ),
                timestamp: Utc::now(),
                evidence: serde_json::json!({
                    "quote_count": recent_quotes,
                    "trade_count": recent_trades
                }),
            });
        }

        if recent_trades > 0 {
            let ratio = recent_quotes as f64 / recent_trades as f64;
            if ratio > self.thresholds.quote_to_trade_ratio {
                return Some(SurveillanceAlert {
                    alert_type: AlertType::ExcessiveQuoting,
                    maker_id: maker_id.to_string(),
                    severity: AlertSeverity::Low,
                    description: format!(
                        "Quote-to-trade ratio: {:.1} (threshold: {:.1})",
                        ratio, self.thresholds.quote_to_trade_ratio
                    ),
                    timestamp: Utc::now(),
                    evidence: serde_json::json!({
                        "quote_count": recent_quotes,
                        "trade_count": recent_trades,
                        "ratio": ratio
                    }),
                });
            }
        }

        None
    }

    /// Get all active alerts
    pub fn get_all_alerts(&self) -> Vec<SurveillanceAlert> {
        let mut all_alerts = Vec::new();

        for maker_id in self.quote_history.keys() {
            all_alerts.extend(self.check_for_alerts(maker_id));
        }

        // Sort by severity (highest first)
        all_alerts.sort_by_key(|a| std::cmp::Reverse(a.severity));

        all_alerts
    }
}

impl Default for MarketSurveillance {
    fn default() -> Self {
        Self::new(SurveillanceThresholds::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quote_validation_success() {
        // Default max_spread_pct is 10%, so use tighter quotes
        // Spread of 0.48 to 0.52 = 0.04 / 0.5 * 100 = 8%
        let validator = QuoteValidator::new(QuoteBands::default());

        let quote = Quote {
            quote_id: "q1".to_string(),
            quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
            bid_price: Some(0.48),
            bid_quantity: Some(100),
            ask_price: Some(0.52),
            ask_quantity: Some(100),
        };

        let result = validator.validate_quote(&quote, Some(0.5));
        assert!(
            result.valid,
            "Expected valid quote, got errors: {:?}",
            result.errors
        );
        assert!(result.errors.is_empty());
    }

    #[test]
    fn test_quote_validation_crossed_market() {
        let validator = QuoteValidator::new(QuoteBands::default());

        let quote = Quote {
            quote_id: "q1".to_string(),
            quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
            bid_price: Some(0.55),
            bid_quantity: Some(100),
            ask_price: Some(0.45), // Ask below bid
            ask_quantity: Some(100),
        };

        let result = validator.validate_quote(&quote, None);
        assert!(!result.valid);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, QuoteValidationError::CrossedMarket { .. })));
    }

    #[test]
    fn test_quote_validation_spread_too_wide() {
        let validator = QuoteValidator::new(QuoteBands {
            max_spread_pct: 5.0,
            ..Default::default()
        });

        let quote = Quote {
            quote_id: "q1".to_string(),
            quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
            bid_price: Some(0.30),
            bid_quantity: Some(100),
            ask_price: Some(0.70), // 80% spread
            ask_quantity: Some(100),
        };

        let result = validator.validate_quote(&quote, None);
        assert!(!result.valid);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, QuoteValidationError::SpreadTooWide { .. })));
    }

    #[test]
    fn test_inventory_monitor() {
        let mut monitor = InventoryMonitor::new();

        let limits = InventoryLimits {
            max_per_interval: 100,
            max_total_position: 500,
            ..Default::default()
        };
        monitor.set_limits("mm1", limits);

        let interval = IntervalRange::new(0, 25);

        // Should succeed
        assert!(monitor.check_trade("mm1", &interval, 50, 5000.0).is_ok());

        // Update inventory
        let mut inventory = InventoryState::new();
        inventory.interval_positions.insert(interval.clone(), 90);
        monitor.update_inventory("mm1", inventory);

        // Should fail - would exceed per-interval limit
        assert!(monitor.check_trade("mm1", &interval, 20, 2000.0).is_err());
    }

    #[test]
    fn test_spoofing_detection() {
        let mut surveillance = MarketSurveillance::new(SurveillanceThresholds {
            min_quote_lifetime_ms: 100,
            ..Default::default()
        });

        // Record many quotes
        for i in 0..20 {
            surveillance.record_quote(
                "mm1",
                Quote {
                    quote_id: format!("q{}", i),
                    quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
                    bid_price: Some(0.45),
                    bid_quantity: Some(100),
                    ask_price: Some(0.55),
                    ask_quantity: Some(100),
                },
            );
        }

        // Cancel most of them quickly
        for i in 0..15 {
            surveillance.record_cancellation("mm1", &format!("q{}", i));
            // Simulate quick cancellation by manually setting time
            if let Some(history) = surveillance.quote_history.get_mut("mm1") {
                for record in history.iter_mut() {
                    if record.quote.quote_id == format!("q{}", i) {
                        record.time_to_cancel_ms = Some(50); // 50ms < 100ms threshold
                    }
                }
            }
        }

        let alerts = surveillance.check_for_alerts("mm1");
        assert!(alerts
            .iter()
            .any(|a| a.alert_type == AlertType::SpoofingDetected));
    }

    #[test]
    fn test_wash_trade_detection() {
        let mut surveillance = MarketSurveillance::new(SurveillanceThresholds {
            max_self_trade_pct: 5.0,
            ..Default::default()
        });

        // Record trades - mix of normal and self-trades
        for _ in 0..10 {
            surveillance.record_trade("mm1", "other", 0.5, 100); // Normal trade
        }

        // Add self-trades (>5%)
        for _ in 0..5 {
            surveillance.record_trade("mm1", "mm1", 0.5, 100); // Self-trade
        }

        let alerts = surveillance.check_for_alerts("mm1");
        assert!(alerts
            .iter()
            .any(|a| a.alert_type == AlertType::WashTradeDetected));
    }

    #[test]
    fn test_makers_near_limits() {
        let mut monitor = InventoryMonitor::new();

        monitor.set_limits(
            "mm1",
            InventoryLimits {
                max_total_position: 1000,
                ..Default::default()
            },
        );

        let mut inventory = InventoryState::new();
        inventory
            .interval_positions
            .insert(IntervalRange::new(0, 25), 850);
        monitor.update_inventory("mm1", inventory);

        let warnings = monitor.makers_near_limits(80.0);
        assert!(!warnings.is_empty());
        assert!(warnings.iter().any(|(id, _)| id == "mm1"));
    }

    #[test]
    fn test_spoofing_custom_min_quick_cancels() {
        let record_quotes = |surveillance: &mut MarketSurveillance| {
            for i in 0..10 {
                surveillance.record_quote(
                    "mm1",
                    Quote {
                        quote_id: format!("q{}", i),
                        quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
                        bid_price: Some(0.45),
                        bid_quantity: Some(100),
                        ask_price: Some(0.55),
                        ask_quantity: Some(100),
                    },
                );
            }
            for i in 0..8 {
                surveillance.record_cancellation("mm1", &format!("q{}", i));
                if let Some(history) = surveillance.quote_history.get_mut("mm1") {
                    for record in history.iter_mut() {
                        if record.quote.quote_id == format!("q{}", i) {
                            record.time_to_cancel_ms = Some(50);
                        }
                    }
                }
            }
        };

        // 8 quick cancels out of 10 quotes is 80%, but below the default minimum of 10
        let mut default_surveillance = MarketSurveillance::default();
        record_quotes(&mut default_surveillance);
        assert!(!default_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::SpoofingDetected));

        let mut custom_surveillance = MarketSurveillance::new(SurveillanceThresholds {
            min_spoofing_quick_cancels: 8,
            ..Default::default()
        });
        record_quotes(&mut custom_surveillance);
        assert!(custom_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::SpoofingDetected));
    }

    #[test]
    fn test_wash_trade_custom_min_self_trades() {
        let record_trades = |surveillance: &mut MarketSurveillance| {
            for _ in 0..7 {
                surveillance.record_trade("mm1", "other", 0.5, 100);
            }
            for _ in 0..3 {
                surveillance.record_trade("mm1", "mm1", 0.5, 100);
            }
        };

        // 3 of 10 trades are self-trades: meets the default minimum of 3
        let mut default_surveillance = MarketSurveillance::default();
        record_trades(&mut default_surveillance);
        assert!(default_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::WashTradeDetected));

        let mut custom_surveillance = MarketSurveillance::new(SurveillanceThresholds {
            min_wash_trade_self_trades: 4,
            ..Default::default()
        });
        record_trades(&mut custom_surveillance);
        assert!(!custom_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::WashTradeDetected));
    }

    #[test]
    fn test_excessive_quoting_custom_max_quotes_without_trades() {
        let record_quotes = |surveillance: &mut MarketSurveillance| {
            for i in 0..5 {
                surveillance.record_quote(
                    "mm1",
                    Quote {
                        quote_id: format!("q{}", i),
                        quote_target: QuoteTarget::Interval(IntervalRange::new(0, 25)),
                        bid_price: Some(0.45),
                        bid_quantity: Some(100),
                        ask_price: Some(0.55),
                        ask_quantity: Some(100),
                    },
                );
            }
        };

        // 5 quotes with no trades is below the default maximum of 100
        let mut default_surveillance = MarketSurveillance::default();
        record_quotes(&mut default_surveillance);
        assert!(!default_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::ExcessiveQuoting));

        let mut custom_surveillance = MarketSurveillance::new(SurveillanceThresholds {
            max_quotes_without_trades: 4,
            ..Default::default()
        });
        record_quotes(&mut custom_surveillance);
        assert!(custom_surveillance
            .check_for_alerts("mm1")
            .iter()
            .any(|a| a.alert_type == AlertType::ExcessiveQuoting));
    }
}
