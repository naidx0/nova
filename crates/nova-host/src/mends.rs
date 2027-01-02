//! A request that its model refused, and what Nova does about it by itself: each thing once for one message, and then it asks.
//! What it did for that message stays until a turn goes well, so neither a press nor another engine does it twice.

/// Goes before a message that its agent had begun with.
pub const BEGAN: &str = "Your last turn broke off after you had begun with this message. Look what is done already before you do any of it \
                         again. Do nothing a second time, and go on.\n\n";
