//! Nova brings itself to its place. There is no installer: the program that a person opened copies itself, and from then
//! on what they open is the **door**, one file that stays where it is and starts the version that counts.
//!
//! ```text
//! Programs\Nova\Nova.exe                     the door: a copy of a version that is known to run
//! Programs\Nova\now                          one small text: which version counts, and which one did before
//! Programs\Nova\versions\0.2.0-1a2b3c4d\     each version whole in a folder of its own, named by its sum
//! ```
//!
//! Changing over is writing `now` new, in one step. Nothing that runs is ever written over, so a program that is killed
//! at any moment leaves the old one or the new one, never half of one. Every step can be done again.

mod behind;
mod home;
mod net;
mod now;
mod off;
mod places;
mod small;
mod system;
mod trial;
mod update;
mod version;

<<<<<<< the-base
pub use home::{Brought, Counts, HANDED, Home, OLDER, Only, SHADERS, Start, went_back};
||||||| ffdb144dc2
pub use home::{Brought, HANDED, Home, OLDER, Only, SHADERS, Start, went_back};
=======
pub use behind::{Behind, Engine};
pub use home::{Brought, HANDED, Home, OLDER, Only, SHADERS, Start, went_back};
>>>>>>> as-it-was
pub use net::get;
pub use now::summed;
pub use places::Places;
pub use small::{hex, opens, whole};
pub use system::{PROGRAM, exe, known_as, made, runs_on};
pub use trial::{Fault, Trial};
pub use update::{Entry, Get, List, No, Reply, SYSTEM, Source, bytes, public, signed};
pub use version::{Id, Made, Version};
