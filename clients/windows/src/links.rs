//! Links `open "NAME"` accepts: http, https and `mailto:` drafts, and a bare
//! domain ("youtube.com", "github.com/user"), which opens as https. Every
//! other scheme is refused, whatever the brain sent: `file:`, `javascript:`,
//! `data:`, `shell:` and `ms-settings:` name files, scripts and parts of
//! Windows. Same rules as the brain's (`freefall/open_links.py`) and the Mac
//! client's (`OpenTarget.swift`). Pure: no DNS, no network.

pub const REFUSED: &str = "open_scheme_refused: Freefall opens web links (http, https) and mailto drafts only";
pub const INVALID: &str =
    "open_invalid_url: This is not a complete web or mail address. Check it, and write spaces as %20";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// An http or https address. `bare`: only a domain was given, which can
    /// be an app's name too ("Paint.NET").
    Web { url: String, bare: bool },
    /// A `mailto:` address: a draft in the mail app, never sent.
    Draft(String),
}

/// The link `name` is. None: it is a name or a path, not a link. An error: a
/// link that is never opened; it must not fall through to the apps.
pub fn parse(name: &str) -> Result<Option<Link>, String> {
    let name = name.trim();
    if let Some(domain) = bare_domain(name) {
        let url = format!("https://{domain}");
        return match web(&domain) {
            true => Ok(Some(Link::Web {
                url,
                bare: !domain.contains(['/', '?', '#']),
            })),
            false => Err(INVALID.into()),
        };
    }
    let Some(scheme) = scheme(name) else { return Ok(None) };
    let rest = &name[scheme.len() + 1..];
    let link = match scheme.as_str() {
        "http" | "https" => rest.strip_prefix("//").filter(|r| web(r)).map(|_| Link::Web {
            url: name.into(),
            bare: false,
        }),
        "mailto" => mail(rest).then(|| Link::Draft(name.into())),
        _ => return Err(REFUSED.into()),
    };
    link.map(Some).ok_or_else(|| INVALID.into())
}

/// `scheme` of `scheme:...`, lowercase. One letter is a drive (`C:\`), never a scheme.
fn scheme(name: &str) -> Option<String> {
    let end = name.find(':')?;
    let scheme = &name[..end];
    let ok = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'));
    ok.then(|| scheme.to_ascii_lowercase())
}

/// Endings of file names and Mac apps that are top-level domains as well:
/// "Notes.app" and "report.zip" are not web addresses.
const LOCAL: [&str; 4] = ["app", "md", "mov", "zip"];

/// `name` as a host with a real top-level domain, its optional port, path
/// and query kept. "budget.csv", "com.apple.Notes" and "Notes" are not.
fn bare_domain(name: &str) -> Option<String> {
    // A dictated full stop after the domain.
    let name = match name.strip_suffix('.') {
        Some(n) if !n.contains(['/', '?', '#']) => n,
        _ => name,
    };
    let host = name.split(['/', '?', '#']).next()?;
    let (domain, port) = host.split_once(':').unwrap_or((host, ""));
    let labels: Vec<&str> = domain.split('.').collect();
    let (last, rest) = labels.split_last()?;
    let last = last.to_ascii_lowercase();
    // com.apple.Notes: a bundle identifier, not a host.
    let reversed = rest.len() >= 2
        && ["com", "org", "net", "io"]
            .iter()
            .any(|t| rest[0].eq_ignore_ascii_case(t));
    let label = |l: &&str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let ok = !rest.is_empty()
        && rest.iter().all(label)
        && !reversed
        && !LOCAL.contains(&last.as_str())
        && TLDS.split_ascii_whitespace().any(|t| t == last)
        && port.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| name.to_string())
}

/// What follows `http://` is a host, with a port, path, query and fragment
/// that a browser takes as they are. No user name or password in it.
fn web(rest: &str) -> bool {
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    clean(rest) && !host.contains(['@', '%']) && host_and_port(host)
}

fn host_and_port(host: &str) -> bool {
    let (name, port) = if let Some(v6) = host.strip_prefix('[') {
        let Some((address, after)) = v6.split_once(']') else {
            return false;
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() || !(after.is_empty() || after.starts_with(':')) {
            return false;
        }
        (address, after.strip_prefix(':'))
    } else {
        match host.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (host, None),
        }
    };
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    !name.is_empty()
        && (host.starts_with('[')
            || name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_')))
        && port.is_none_or(|p| digits(p) && p.parse::<u16>().is_ok_and(|n| n > 0))
}

/// `name@host` with at most a subject and a body: never other fields, which
/// mail programs read as options (attachments, hidden recipients).
fn mail(rest: &str) -> bool {
    let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
    let address = to.split_once('@').is_some_and(|(name, host)| {
        !name.is_empty()
            && !name.contains(['/', ':', ',', ';', '&', '%'])
            && !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    });
    let field = |f: &str| {
        f.split_once('=')
            .is_some_and(|(k, _)| ["subject", "body"].iter().any(|ok| k.eq_ignore_ascii_case(ok)))
    };
    clean(rest) && !rest.contains('#') && address && (query.is_empty() || query.split('&').all(field))
}

/// No space, quote or character that cannot be seen, also not hidden behind
/// %XX, and no broken %XX.
fn clean(s: &str) -> bool {
    let plain = !s
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '\\' | '"' | '<' | '>'));
    plain && unescape(s).is_some_and(|s| !s.chars().any(hidden))
}

/// `%XX` decoded; None for a `%` without two hex digits.
fn unescape(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// Control and formatting characters, such as the one that shows text right
/// to left, and spaces other than the ordinary one.
fn hidden(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Top-level domains of the IANA root zone, ASCII names only: the brain's
/// list (`src/freefall/tlds.py`, version 2026121600). A test compares them.
const TLDS: &str = "
aaa aarp abb abbott abbvie abc able abogado abudhabi ac academy accenture accountant accountants aco actor ad ads
adult ae aeg aero aetna af afl africa ag agakhan agency ai aig airbus airforce airtel akdn al alibaba alipay allfinanz
allstate ally alsace alstom am amazon americanexpress americanfamily amex amfam amica amsterdam analytics android
anquan anz ao aol apartments app apple aq aquarelle ar arab aramco archi army arpa art arte as asda asia associates at
athleta attorney au auction audi audible audio auspost author auto autos aw aws ax axa az azure ba baby baidu banamex
band bank bar barcelona barclaycard barclays barefoot bargains baseball basketball bauhaus bayern bb bbc bbt bbva bcg
bcn bd be beats beauty beer berlin best bestbuy bet bf bg bh bharti bi bible bid bike bing bingo bio biz bj black
blackfriday blockbuster blog bloomberg blue bm bms bmw bn bnpparibas bo boats boehringer bofa bom bond boo book
booking bosch bostik boston bot boutique box br bradesco bridgestone broadway broker brother brussels bs bt build
builders business buy buzz bv bw by bz bzh ca cab cafe cal call calvinklein cam camera camp canon capetown capital
capitalone car caravan cards care career careers cars casa case cash casino cat catering catholic cba cbn cbre cc cd
center ceo cern cf cfa cfd cg ch chanel channel charity chase chat cheap chintai christmas chrome church ci cipriani
circle cisco citadel citi citic city ck cl claims cleaning click clinic clinique clothing cloud club clubmed cm cn co
coach codes coffee college cologne com commbank community company compare computer comsec condos construction
consulting contact contractors cooking cool coop corsica country coupon coupons courses cpa cr credit creditcard
creditunion cricket crown crs cruise cruises cu cuisinella cv cw cx cy cymru cyou cz dad dance data date dating datsun
day dclk dds de deal dealer deals degree delivery dell deloitte delta democrat dental dentist desi design dev dhl
diamonds diet digital direct directory discount discover dish diy dj dk dm dnp do docs doctor dog domains dot download
drive dtv dubai dupont durban dvag dvr dz earth eat ec eco edeka edu education ee eg email emerck energy engineer
engineering enterprises epson equipment er ericsson erni es esq estate et eu eurovision eus events exchange expert
exposed express extraspace fage fail fairwinds faith family fan fans farm farmers fashion fast fedex feedback ferrari
ferrero fi fidelity fido film final finance financial fire firestone firmdale fish fishing fit fitness fj fk flickr
flights flir florist flowers fly fm fo foo food football ford forex forsale forum foundation fox fr free fresenius frl
frogans frontier ftr fujitsu fun fund furniture futbol fyi ga gal gallery gallo gallup game games gap garden gay gb
gbiz gd gdn ge gea gent genting george gf gg ggee gh gi gift gifts gives giving gl glass gle global globo gm gmail
gmbh gmo gmx gn godaddy gold goldpoint golf goodyear goog google gop got gov gp gq gr grainger graphics gratis green
gripe grocery group gs gt gu gucci guge guide guitars guru gw gy hair hamburg hangout haus hbo hdfc hdfcbank health
healthcare help here hermes hiphop hisamitsu hitachi hiv hk hkt hm hn hockey holdings holiday homedepot homegoods
homes homesense honda horse hospital host hosting hot hotels hotmail house how hr hsbc ht hu hughes hyatt hyundai ibm
icbc ice icu id ie ieee ifm ikano il im imamat imdb immo immobilien in inc industries infiniti info ing ink institute
insurance insure int international intuit investments io ipiranga iq ir irish is ismaili ist istanbul it itau itv
jaguar java jcb je jeep jetzt jewelry jio jll jm jmp jnj jo jobs joburg jot joy jp jpmorgan jprs juegos kaufen kddi ke
kerryhotels kerryproperties kfh kg kh ki kia kids kim kindle kitchen kiwi km kn koeln komatsu kosher kp kpmg kpn kr
krd kred kuokgroup kw ky kyoto kz la lacaixa lamborghini lamer land landrover lanxess lasalle lat latino latrobe law
lawyer lb lc lds lease leclerc lefrak legal lego lexus lgbt li lidl life lifeinsurance lifestyle lighting like lilly
limited limo lincoln link live living lk llc llp loan loans locker locus lol london lotte lotto love lpl lplfinancial
lr ls lt ltd ltda lu lundbeck luxe luxury lv ly ma madrid maif maison makeup man management mango map market marketing
markets marriott marshalls mattel mba mc mckinsey md me med media meet melbourne meme memorial men menu merck merckmsd
mg mh miami microsoft mil mini mint mit mitsubishi mk ml mlb mls mm mma mn mo mobi mobile moda moe moi mom monash
money monster mormon mortgage moscow moto motorcycles mov movie mp mq mr ms msd mt mtn mtr mu museum music mv mw mx my
mz na nab nagoya name navy nba nc ne nec net netbank netflix network neustar new news next nextdirect nexus nf nfl ng
ngo nhk ni nico nike nikon ninja nissan nissay nl no nokia norton now nowruz nowtv np nr nra nrw ntt nu nyc nz obi
observer office okinawa olayan olayangroup ollo om omega one ong onl online ooo open oracle orange org organic origins
osaka otsuka ott ovh pa page panasonic paris pars partners parts party pay pccw pe pet pf pfizer pg ph pharmacy phd
philips phone photo photography photos physio pics pictet pictures pid pin ping pink pioneer pizza pk pl place play
playstation plumbing plus pm pn pnc pohl poker politie porn post pr praxi press prime pro prod productions prof
progressive promo properties property protection pru prudential ps pt pub pw pwc py qa qpon quebec quest racing radio
re read realestate realtor realty recipes red redumbrella rehab reise reisen reit reliance ren rent rentals repair
report republican rest restaurant review reviews rexroth rich richardli ricoh ril rio rip ro rocks rodeo rogers room
rs rsvp ru rugby ruhr run rw rwe ryukyu sa saarland safe safety sakura sale salon samsclub samsung sandvik
sandvikcoromant sanofi sap sarl sas save saxo sb sbi sbs sc scb schaeffler schmidt scholarships school schule schwarz
science scot sd se search seat secure security seek select sener services seven sew sex sexy sfr sg sh shangrila sharp
shell shia shiksha shoes shop shopping shouji show si silk sina singles site sj sk ski skin sky skype sl sling sm
smart smile sn sncf so soccer social softbank software sohu solar solutions song sony soy spa space sport spot sr srl
ss st stada staples star statebank statefarm stc stcgroup stockholm storage store stream studio study style su sucks
supplies supply support surf surgery suzuki sv swatch swiss sx sy sydney systems sz tab taipei talk taobao target
tatamotors tatar tattoo tax taxi tc tci td tdk team tech technology tel temasek tennis teva tf tg th thd theater
theatre tiaa tickets tienda tips tires tirol tj tjmaxx tjx tk tkmaxx tl tm tmall tn to today tokyo tools top toray
toshiba total tours town toyota toys tr trade trading training travel travelers travelersinsurance trust trv tt tube
tui tunes tushu tv tvs tw tz ua ubank ubs ug uk unicom university uno uol ups us uy uz va vacations vana vanguard vc
ve vegas ventures verisign versicherung vet vg vi viajes video vig viking villas vin vip virgin visa vision viva vivo
vlaanderen vn vodka volvo vote voting voto voyage vu wales walmart walter wang wanggou watch watches weather
weatherchannel web webcam weber website wed wedding weibo weir wf whoswho wien wiki williamhill win windows wine
winners wme woodside work works world wow ws wtc wtf xbox xerox xin xxx xyz yachts yahoo yamaxun yandex ye yodobashi
yoga yokohama you youtube yt yun za zappos zara zero zip zm zone zuerich zw
";

#[cfg(test)]
mod tests {
    use super::*;

    fn web(url: &str, bare: bool) -> Result<Option<Link>, String> {
        Ok(Some(Link::Web { url: url.into(), bare }))
    }

    #[test]
    fn web_addresses_and_drafts_are_links_as_given() {
        for url in [
            "https://example.org/a?b=c#d",
            "HTTP://example.org:8080",
            "https://[::1]:443/x",
            "https://example.org/%C3%A9",
            "http://localhost:3000",
            "https://example.org/?to=a@b",
        ] {
            assert_eq!(parse(url), web(url, false), "{url}");
        }
        for mail in [
            "mailto:a@example.org",
            "mailto:a@example.org?subject=Hi%20there&body=x",
            "MAILTO:a.b@example.org?Subject=x",
        ] {
            assert_eq!(parse(mail), Ok(Some(Link::Draft(mail.into()))), "{mail}");
        }
    }

    #[test]
    fn a_bare_domain_opens_as_https() {
        assert_eq!(parse("youtube.com"), web("https://youtube.com", true));
        assert_eq!(parse(" Amazon.com. "), web("https://Amazon.com", true));
        assert_eq!(parse("news.bbc.co.uk"), web("https://news.bbc.co.uk", true));
        assert_eq!(parse("github.com/user"), web("https://github.com/user", false));
        assert_eq!(parse("example.com?q=1"), web("https://example.com?q=1", false));
        assert_eq!(
            parse("example.org:8443/path."),
            web("https://example.org:8443/path.", false)
        );
        assert_eq!(
            parse("github.com/a b"),
            Err(INVALID.into()),
            "never an app named like that"
        );
        assert_eq!(parse("example.org:99999"), Err(INVALID.into()));
    }

    #[test]
    fn names_files_and_paths_are_no_links() {
        for name in [
            "Safari",
            "Notes.app",
            "budget.csv",
            "report.zip",
            "README.md",
            "com.apple.Notes",
            "org.mozilla.firefox.com",
            "photo.heic",
            "notepad.exe",
            "-a.com",
            "a..com",
            ".com",
            "com",
            "7-Zip",
            "Paint 3D",
            r"C:\Users",
            "C:/Users",
            "d:",
            r"\\server\share",
            "~/Downloads",
            "",
            "youtube.com is great",
        ] {
            assert_eq!(parse(name), Ok(None), "{name}");
        }
    }

    #[test]
    fn every_other_scheme_is_refused() {
        for name in [
            "file:///C:/Windows/System32/cmd.exe",
            "FILE:///etc/passwd",
            "javascript:alert(1)",
            "JavaScript:alert(document.cookie)",
            "data:text/html,hello",
            "vbscript:msgbox(1)",
            "ms-settings:privacy",
            "ms-msdt:/id PCWDiagnostic",
            "search-ms:query=x",
            "shell:startup",
            "shell:AppsFolder",
            "ftp://example.org",
            "ssh://user@example.org",
            "smb://server/share",
            "tel:+15555550100",
            "vscode://file/tmp/run.sh",
            "steam://run/1",
            "about:blank",
            "custom:hello",
            "localhost:3000",
        ] {
            assert_eq!(parse(name), Err(REFUSED.into()), "{name}");
        }
    }

    #[test]
    fn broken_or_disguised_addresses_are_invalid() {
        for name in [
            "https://",
            "https:example.org",
            "https:///missing",
            "https://a b",
            "https://example.org/\"x",
            "https://example.org/%zz",
            "https://example.org/%0",
            "https://example.org/%00",
            "https://example.org/%E2%80%AEfdp.exe",
            "https://example.org/\u{202e}x",
            "https://user@example.org",
            "https://user:secret@example.org",
            "https://ex%61mple.org",
            "https://example.org:0",
            "https://example.org:65536",
            "https://example.org:",
            "https://example.org:+80",
            "https://[1.2.3.4]/",
            "https://[::1",
            "https://x[::1]/",
            "https://[::1]x/",
            "https://exa|mple.org",
            "mailto:missing",
            "mailto:",
            "mailto://a@example.org",
            "mailto:a@example.org#x",
            "mailto:a@example.org,b@example.org",
            "mailto:a@example.org?cc=b@example.org",
            "mailto:a@example.org?attach=C:%5Cx",
            "mailto:a@example.org?subject",
            "mailto:a@example.org?subject=x%0Aheader",
            "mailto:a@b@example.org",
        ] {
            assert_eq!(parse(name), Err(INVALID.into()), "{name}");
        }
    }

    #[test]
    fn the_top_level_domains_are_the_brains() {
        let tlds: Vec<&str> = TLDS.split_ascii_whitespace().collect();
        assert!(tlds.len() > 1000 && tlds.iter().all(|t| t.bytes().all(|b| b.is_ascii_lowercase())));
        let brain = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/freefall/tlds.py");
        let Ok(brain) = std::fs::read_to_string(brain) else {
            return;
        }; // built without the brain next to it
        let brain = brain.split("\"\"\"").nth(3).expect("the list in quotes");
        assert!(
            brain.split_ascii_whitespace().eq(tlds),
            "refresh TLDS from src/freefall/tlds.py"
        );
    }
}
