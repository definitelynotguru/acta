use rune::tok::type_;
use rune::{Cursor, Cx, El, Tx, col, row, text};

use crate::AppState;
use crate::shell::{divider, page_card, page_title, section_title};
use crate::theme::AwTheme;

fn external_link(key: &'static str, label: &'static str, url: &'static str, t: AwTheme) -> El {
    text(label)
        .font(type_::BODY)
        .color(t.primary)
        .key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url(url);
        })
}

fn bullet(parts: Vec<El>) -> El {
    row()
        .items_start()
        .flex_wrap()
        .gap(4.0)
        .child(text("•").font(type_::BODY))
        .children(parts)
}

fn link_sentence(
    prefix: &'static str,
    key: &'static str,
    label: &'static str,
    url: &'static str,
    suffix: &'static str,
    t: AwTheme,
) -> El {
    row()
        .flex_wrap()
        .items_baseline()
        .gap(3.0)
        .child(text(prefix).font(type_::BODY).color(t.text))
        .child(external_link(key, label, url, t))
        .child(text(suffix).font(type_::BODY).color(t.text))
}

#[derive(Default)]
pub struct State {
    pub placeholder: (),
}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    page_card("page-home", t)
        .gap(12.0)
        .child(page_title("Welcome to ActivityWatch", t))
        .child(text("We've come a long way but we still need users (like you!) to provide feedback and help us turn ActivityWatch into a successful project. We'd love to hear any ideas you have for improvements.").font(type_::BODY).color(t.text).w_full().wrap())
        .child(text("If you are a developer, we hope you can contribute by writing a watcher, visualization, or something else, and share it with us on the forum!").font(type_::BODY).color(t.text).w_full().wrap())
        .child(text("Thank you for using ActivityWatch!").font(type_::BODY).color(t.text))
        .child(link_sentence("", "home-survey", "Fill out our user survey", "https://forms.gle/q2w9BBeZ9yqf5hnx5", " or ", t)
            .child(external_link("home-vote-inline", "vote on features on the forum", "https://forum.activitywatch.net/c/features", t))
            .child(text(" to help shape what comes next.").font(type_::BODY).color(t.text)))
        .child(divider(t).mt(8.0).mb(4.0))
        .child(row().w_full().items_start().gap(30.0)
            .child(col().w(420.0).gap(10.0)
                .child(section_title("Spread the word", t))
                .child(text("Nothing is as motivating as getting ActivityWatch into the hands of users. By sharing it you get us to make ActivityWatch even better!").font(type_::BODY).color(t.text).w_full().wrap())
                .child(bullet(vec![text("Give us a like and a review on ").font(type_::BODY).color(t.text), external_link("home-alternativeto", "AlternativeTo", "https://alternativeto.net/software/activitywatch/", t)]))
                .child(bullet(vec![text("Vote on us at ").font(type_::BODY).color(t.text), external_link("home-producthunt", "ProductHunt", "https://www.producthunt.com/posts/activitywatch", t)]))
                .child(bullet(vec![text("Follow us and spread the word on ").font(type_::BODY).color(t.text), external_link("home-twitter", "Twitter", "https://twitter.com/ActivityWatchIt", t), text(" / ").font(type_::BODY).color(t.text), external_link("home-facebook", "Facebook", "https://www.facebook.com/ActivityWatchIO", t)]))
                .child(bullet(vec![text("Star us on ").font(type_::BODY).color(t.text), external_link("home-github", "GitHub", "https://github.com/ActivityWatch/activitywatch", t)])))
            .child(col().w(420.0).gap(10.0)
                .child(section_title("Support us!", t))
                .child(link_sentence("The best way to keep ActivityWatch maintained is a subscription — from $5/month, every feature stays free, cancel anytime. ", "home-support", "Support ActivityWatch →", "https://activitywatch.net/support/", "", t))
                .child(text("Do you like ActivityWatch? Has it helped you? Help us help you by donating! You can donate to us via:").font(type_::BODY).color(t.text).w_full().wrap())
                .child(bullet(vec![external_link("home-patreon", "Patreon", "https://www.patreon.com/activitywatch", t)]))
                .child(bullet(vec![external_link("home-opencollective", "Open Collective", "https://opencollective.com/activitywatch", t)]))
                .child(bullet(vec![external_link("home-liberapay", "Liberapay", "https://liberapay.com/ActivityWatch", t)]))
                .child(bullet(vec![external_link("home-other-methods", "Other methods (incl. cryptocurrency)", "https://activitywatch.net/donate/", t)]))
                .child(link_sentence("For more info, please visit the ", "home-donate", "donation page on the website", "https://activitywatch.net/donate/", ".", t))))
        .child(divider(t).mt(8.0).mb(4.0))
        .child(row().w_full().items_start().gap(30.0)
            .child(col().w(420.0).gap(7.0)
                .child(section_title("Resources", t))
                .child(bullet(vec![external_link("home-website", "Website", "https://activitywatch.net/", t)]))
                .child(bullet(vec![external_link("home-docs", "Documentation", "https://docs.activitywatch.net/", t)]))
                .child(bullet(vec![external_link("home-forum", "Forum", "https://forum.activitywatch.net/", t)]))
                .child(bullet(vec![external_link("home-discord", "Discord", "https://discord.gg/vDskV9q", t)]))
                .child(bullet(vec![external_link("home-reddit", "Reddit", "https://www.reddit.com/r/activitywatch/", t)]))
                .child(bullet(vec![external_link("home-github-resource", "GitHub", "https://github.com/ActivityWatch", t)])))
            .child(col().w(420.0).gap(8.0)
                .child(section_title("What we're working on", t))
                .child(link_sentence("Stay up to date with the ", "home-dev-updates", "development updates", "https://activitywatch.net/updates/", " and follow the project on ", t)
                    .child(external_link("home-github-release", "GitHub", "https://github.com/ActivityWatch/activitywatch/releases", t))
                    .child(text(" for release notes.").font(type_::BODY).color(t.text)))))
}
