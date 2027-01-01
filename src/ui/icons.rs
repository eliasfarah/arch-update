use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::{collections::HashMap, fs, path::PathBuf, sync::OnceLock};

fn catalog() -> &'static HashMap<String, PathBuf> {
    static INDEX: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut icons = HashMap::new();
        for repo in ["core", "extra", "multilib"] {
            let dir = format!("/usr/share/swcatalog/icons/archlinux-arch-{repo}/64x64");
            for item in fs::read_dir(dir).into_iter().flatten().flatten() {
                // Arch's AppStream cache uses <pkgname>_<icon>.<format>.
                if let Some((pkg, _)) = item.file_name().to_string_lossy().split_once('_') {
                    icons.entry(pkg.to_owned()).or_insert_with(|| item.path());
                }
            }
        }
        icons
    })
}

fn category(name: &str, group: &str, description: &str) -> (&'static str, &'static str) {
    let summary = description.to_ascii_lowercase();
    if name.contains("-i18n-") || summary.contains("language pack") {
        ("preferences-desktop-locale-symbolic", "teal")
    } else if summary.contains("extension") || summary.contains("plugin") {
        ("application-x-addon-symbolic", "violet")
    } else if summary.contains("audio") || summary.contains("sound") {
        ("audio-x-generic-symbolic", "amber")
    } else if summary.contains("video") {
        ("video-x-generic-symbolic", "teal")
    } else if name.starts_with("lib")
        || summary.contains("library")
        || name.starts_with("python-")
        || name.starts_with("perl-")
    {
        ("application-x-sharedlib-symbolic", "violet")
    } else if name.starts_with("ttf-") || name.starts_with("otf-") || name.contains("-fonts") {
        ("font-x-generic-symbolic", "teal")
    } else if name.contains("firmware") || name.ends_with("-ucode") {
        ("application-x-firmware-symbolic", "amber")
    } else if name.starts_with("linux") || group == "core" {
        ("preferences-system-symbolic", "blue")
    } else if name.ends_with("-git") || name.ends_with("-cli") {
        ("utilities-terminal-symbolic", "teal")
    } else if group == "aur" {
        ("system-users-symbolic", "violet")
    } else {
        ("package-x-generic-symbolic", "blue")
    }
}

pub fn small(name: &str) -> gtk::Image {
    resolve(name, "extra", "", 20)
}

pub fn package(name: &str, group: &str, description: &str) -> gtk::Image {
    resolve(name, group, description, 36)
}

fn resolve(name: &str, group: &str, description: &str, size: i32) -> gtk::Image {
    let image = gtk::Image::new();
    image.set_valign(gtk::Align::Center);
    image.set_pixel_size(size);
    let base = name
        .strip_suffix("-bin")
        .or_else(|| name.strip_suffix("-git"))
        .unwrap_or(name);
    let theme = gtk::IconTheme::for_display(&WidgetExt::display(&image));
    for id in [name, base] {
        if let Some(icon) =
            gio::DesktopAppInfo::new(&format!("{id}.desktop")).and_then(|app| app.icon())
            && theme.has_gicon(&icon)
        {
            image.set_from_gicon(&icon);
            return image;
        }
        if theme.has_icon(id) {
            image.set_icon_name(Some(id));
            return image;
        }
        if name == base {
            break;
        }
    }

    let (icon, color) = category(name, group, description);
    image.set_icon_name(Some(icon));
    image.set_pixel_size(18);
    if size == 36 {
        image.set_css_classes(&["package-icon", color]);
    } else {
        image.add_css_class("package-activity");
    }
    let name = name.to_owned();
    let base = base.to_owned();
    glib::spawn_future_local(glib::clone!(
        #[weak]
        image,
        async move {
            let texture = gio::spawn_blocking(move || {
                let file = catalog().get(&name).or_else(|| catalog().get(&base))?;
                gdk::Texture::from_filename(file).ok()
            })
            .await;
            if let Ok(Some(texture)) = texture {
                image.set_css_classes(&[]);
                image.set_pixel_size(size);
                image.set_paintable(Some(&texture));
            }
        }
    ));
    image
}
