//! Sign-in with Google Identity Services: the Google button, which delivers the ID token.

use google_signin_client::{
    initialize, render_button, ButtonType, GsiButtonConfiguration, IdConfiguration,
};
use web_sys::HtmlElement;
use yew::Callback;

/// Renders the Google button into `container`; `on_token` gets the ID token after the user signed in.
pub fn mount_button(client_id: &str, container: HtmlElement, on_token: Callback<Box<str>>) {
    let mut configuration = IdConfiguration::new(client_id.to_string());
    configuration.set_callback(Box::new(move |response| {
        on_token.emit(response.credential().to_string().into_boxed_str());
    }));
    initialize(configuration);
    render_button(container, GsiButtonConfiguration::new(ButtonType::Standard));
}
