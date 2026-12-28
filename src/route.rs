//! Route table for the application.
//!
//! `unreachable_code` is allowed for this whole module rather than on the enum
//! itself because an `#[allow]` on the item does not reach the impls generated
//! by the `Routable` derive. Since rustc 1.100 the derive emits a `FromStr`
//! error mapping for route segments whose parse error is `Infallible` (the
//! `/:..segments` catch-all below), which the compiler reports as an
//! unreachable call. Upstream tracking:
//! https://github.com/DioxusLabs/dioxus/issues/6095
#![allow(unreachable_code)]

use dioxus::prelude::*;
use dioxus_router::Routable;
use jiff::civil::Date;

use crate::{
    NotFound,
    components::{consumables, navbar::Navbar, schedules, timeline, users},
    models::UserId,
    views::{
        ConsumableList, Home, IncompleteList, Login, Logout, ScheduleList, TimelineList,
        UserDetail, UserList,
    },
};

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[route("/login")]
    Login {},
    #[route("/logout")]
    Logout {},
    #[layout(Navbar)]
    #[route("/")]
    Home {  },
    #[route("/incomplete")]
    IncompleteList { },
    #[route("/:date?:dialog")]
    TimelineList { date: Date, dialog: timeline::DialogReference},
    #[route("/users?:dialog")]
    UserList { dialog: users::ListDialogReference },
    #[route("/users/:user_id?:dialog")]
    UserDetail { user_id: UserId, dialog: users::DetailsDialogReference },
    #[route("/consumables?:dialog")]
    ConsumableList {dialog: consumables::ListDialogReference },
    #[route("/schedules?:dialog")]
    ScheduleList { dialog: schedules::ListDialogReference },
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}
