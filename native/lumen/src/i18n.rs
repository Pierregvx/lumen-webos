// Lumen Native in French or English, like the web Lumen (app/src/lib/i18n.ts): `language` in the shared settings is auto, en or fr,
// and auto follows the TV's menu language. The key is the English text, so anything without a row (app, channel and folder names,
// titles) is shown as written. The FR table was made by tools/gen_native_i18n.py from the web table plus the native's own words.

use std::sync::atomic::{AtomicBool, Ordering};

static FRENCH: AtomicBool = AtomicBool::new(false);

/// Whether to show French: `pref` is the shared `language` setting, `tv` the TV's menu locale ("fr-FR").
pub fn wants_french(pref: &str, tv: &str) -> bool {
    let base = if pref.is_empty() || pref == "auto" { tv } else { pref };
    base.get(..2).is_some_and(|code| code.eq_ignore_ascii_case("fr"))
}

/// Sets the language for everything drawn from now on. Says whether it changed.
pub fn choose(pref: &str, tv: &str) -> bool {
    let french = wants_french(pref, tv);
    FRENCH.swap(french, Ordering::Relaxed) != french
}

pub fn french() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

/// The text in the chosen language, keyed by its English words.
pub fn t(en: &str) -> &str {
    if french() {
        fr(en).unwrap_or(en)
    } else {
        en
    }
}

/// `t` for an English word with two meanings: `key` names this one ("Clear (keyboard)") and has its own French row.
pub fn t_as<'a>(key: &str, en: &'a str) -> &'a str {
    if french() {
        fr(key).unwrap_or(en)
    } else {
        en
    }
}

/// `t` with a number put in for `{n}`.
pub fn tn(en: &str, n: impl std::fmt::Display) -> String {
    t(en).replace("{n}", &n.to_string())
}

/// `t` with a word put in for `%s`.
pub fn ts(en: &str, s: &str) -> String {
    t(en).replace("%s", s)
}

/// Marks a text kept in a constant, which `t` translates where it is shown (so the key check below finds it).
pub const fn later(en: &'static str) -> &'static str {
    en
}

pub fn fr(en: &str) -> Option<&'static str> {
    FR.binary_search_by(|(key, _)| (*key).cmp(en)).ok().map(|at| FR[at].1)
}

const DAYS_FR: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/// "lundi 30 novembre", as the web page's toLocaleDateString('fr-FR') reads.
pub fn date_fr(weekday: usize, day: u32, month: usize) -> String {
    format!("{} {} {}", DAYS_FR[weekday % 7], day, MONTHS_FR[month % 12])
}

/// A short day name for the forecast and the Guide ("lun.").
pub fn short_day_fr(weekday: usize) -> String {
    format!("{}.", &DAYS_FR[weekday % 7][..3])
}

// BEGIN FR (tools/gen_native_i18n.py)
const FR: &[(&str, &str)] = &[
    ("%s is not built yet", "%s n'est pas encore là"),
    ("(after a restart)", "(après un redémarrage)"),
    ("1 min", "1 min"),
    ("1 minute", "1 minute"),
    ("1 picture picked.", "1 image choisie."),
    ("10 seconds", "10 secondes"),
    ("12-hour", "12 heures"),
    ("15 min", "15 min"),
    ("2 minutes", "2 minutes"),
    ("20 seconds", "20 secondes"),
    ("24-hour", "24 heures"),
    ("30 min", "30 min"),
    ("30 sec", "30 s"),
    ("30 seconds", "30 secondes"),
    ("5 min", "5 min"),
    ("5 minutes", "5 minutes"),
    ("60 min", "60 min"),
    ("A darker wallpaper, easier on the eyes in a dark room. At night: between 7 pm and 6 am.", "Un fond d'écran plus sombre, plus doux pour les yeux dans une pièce noire. La nuit : entre 19 h et 6 h."),
    ("A dot over the apps that are open.", "Un point au-dessus des applis ouvertes."),
    ("A live picture of the channel in focus in the Guide. It starts when you stop on a channel for a moment, so flicking through does not tune each one.", "L'image en direct de la chaîne sélectionnée dans le Guide. Elle démarre quand tu t'arrêtes un instant sur une chaîne : faire défiler ne les règle pas une à une."),
    ("A row of TV channels under your apps, showing what is on now and next, with the Guide at the end. OK on a channel opens Live TV on it. Settings > Channels picks the channels.", "Une rangée de chaînes sous tes applis, avec le programme en cours et le suivant, et le Guide au bout. OK sur une chaîne ouvre la TV en direct dessus. Réglages > Chaînes choisit les chaînes."),
    ("A software update can remove root, and with it Lumen's TV scripts. This is the Homebrew Channel's own switch, and takes effect after the TV restarts.", "Une mise à jour du logiciel peut retirer le root, et avec lui les scripts TV de Lumen. C'est le réglage du Homebrew Channel lui-même ; il prend effet au redémarrage de la TV."),
    ("ABC", "ABC"),
    ("AI Sound", "AI Sound"),
    ("AI Sound Pro", "AI Sound Pro"),
    ("AM/PM on the clock", "AM/PM sur l'horloge"),
    ("API key", "Clé API"),
    ("Add to Folder", "Ajouter à un dossier"),
    ("Address first", "Adresse d'abord"),
    ("All", "Tout"),
    ("All photos", "Toutes les photos"),
    ("All settings", "Tous les réglages"),
    ("Already rated", "Déjà noté"),
    ("Already withdrawn. LG's own menus can give them again.", "Déjà retirés. Les menus de LG peuvent les redonner."),
    ("Always", "Toujours"),
    ("Another draw", "Autre tirage"),
    ("Another tool has written the start-up file. Lumen leaves it alone.", "Un autre outil a écrit le fichier de démarrage. Lumen n'y touche pas."),
    ("Any", "Tous"),
    ("Appearance", "Apparence"),
    ("Apps", "Applications"),
    ("Apps per row", "Applis par rangée"),
    ("Apr", "avr."),
    ("Arrows and OK type · Down reaches the results", "Flèches et OK pour taper · Bas pour les résultats"),
    ("Arrows and OK type · Save keeps it · Back cancels", "Flèches et OK pour taper · Enregistrer garde · Retour annule"),
    ("Arrows move it · OK puts it down · Back cancels", "Flèches pour déplacer · OK pour poser · Retour annule"),
    ("Art", "Art"),
    ("As the TV is set", "Comme réglé sur la TV"),
    ("At night", "La nuit"),
    ("At once", "D'un coup"),
    ("Audio", "Audio"),
    ("Aug", "août"),
    ("Auto", "Auto"),
    ("Auto follows the TV's own 12/24-hour setting. Choose 12-hour or 24-hour to override it.", "Auto suit le réglage 12/24 h de la TV. Choisis 12 h ou 24 h pour l'imposer."),
    ("Available", "Disponible"),
    ("Backlight", "Rétroéclairage"),
    ("Best available", "Meilleure dispo"),
    ("Block LG ad servers", "Bloquer les serveurs pub LG"),
    ("Block TV software updates", "Bloquer les mises à jour de la TV"),
    ("Blocks LG's ad, tracking and screen recognition servers on the TV itself. The Content Store, app updates and streaming apps keep working.", "Bloque, sur la TV même, les serveurs de pub, de pistage et de reconnaissance d'écran de LG. Le Content Store, les mises à jour d'applis et les applis de streaming marchent toujours."),
    ("Brightness", "Luminosité"),
    ("Brightness schedule", "Programme de luminosité"),
    ("Cancel", "Annuler"),
    ("Cast", "Casting"),
    ("Change", "Passage"),
    ("Change wallpaper automatically", "Changer le fond automatiquement"),
    ("Channels", "Chaînes"),
    ("Checking", "Vérification…"),
    ("Checks the address and the key with your server. When it passes, Lumen saves them on the TV and your Immich photos can be the wallpaper and the screensaver.", "Vérifie l'adresse et la clé auprès de ton serveur. Si c'est bon, Lumen les garde sur la TV et tes photos Immich peuvent servir de fond d'écran et d'économiseur."),
    ("Choose wallpaper", "Choisir le fond d'écran"),
    ("Cinema", "Cinéma"),
    ("Claude's picks at the top of Discover. Off: the row goes and Claude is not asked.", "Les choix de Claude en haut de Découvrir. Désactivé : la rangée disparaît et Claude n'est pas sollicité."),
    ("Clear", "Dégagé"),
    ("Clear (keyboard)", "Tout effacer"),
    ("Clear Voice", "Voix claire"),
    ("Clock", "Horloge"),
    ("Cloudy", "Nuageux"),
    ("Code %s: in Jellyfin on your phone, open your avatar > Quick Connect and type it. Lumen waits for it for 3 minutes.", "Code %s : dans Jellyfin sur ton téléphone, ouvre ton avatar > Quick Connect et tape-le. Lumen l'attend 3 minutes."),
    ("Connected", "Connecté"),
    ("Connected to Immich", "Connecté à Immich"),
    ("Control Center", "Centre de contrôle"),
    ("Could not check", "Vérification impossible"),
    ("Could not fetch a wallpaper", "Impossible de récupérer un fond d'écran"),
    ("Could not install the TV scripts", "Impossible d'installer les scripts TV"),
    ("Could not read the inputs", "Impossible de lire les entrées"),
    ("Couldn't change Eye Comfort", "Impossible de changer le confort visuel"),
    ("Couldn't change the backlight", "Impossible de changer le rétroéclairage"),
    ("Couldn't change the picture mode", "Impossible de changer le mode d'image"),
    ("Couldn't draw tonight's titles", "Le tirage de ce soir n’a pas marché"),
    ("Couldn't open %s", "Impossible d'ouvrir %s"),
    ("Couldn't open YouTube", "Impossible d'ouvrir YouTube"),
    ("Couldn't reach Home Assistant", "Home Assistant ne répond pas"),
    ("Couldn't restart the TV (it needs the Homebrew Channel)", "Impossible de redémarrer la TV (il faut le Homebrew Channel)"),
    ("Couldn't save the Immich settings on the TV", "Impossible d'enregistrer les réglages Immich sur la TV"),
    ("Couldn't set the sleep timer", "Impossible de régler la mise en veille"),
    ("Couldn't turn the screen off (it needs the Homebrew Channel)", "Impossible d'éteindre l'écran (il faut le Homebrew Channel)"),
    ("Custom", "Personnalisé"),
    ("Date and weather", "Date et météo"),
    ("Day brightness", "Luminosité de jour"),
    ("Day starts", "Début du jour"),
    ("Dec", "déc."),
    ("Declined", "Refusée"),
    ("Delete", "Effacer"),
    ("Deselect all", "Tout retirer"),
    ("Dim", "Atténuée"),
    ("Dim the wallpaper", "Assombrir le fond"),
    ("Disabled", "Désactivé"),
    ("Discover", "Découvrir"),
    ("Dock hides after", "Le dock se cache après"),
    ("Dock over apps", "Dock sur les applis"),
    ("Done", "Terminé"),
    ("Downloadable", "Téléchargeable"),
    ("Downloading", "Téléchargement"),
    ("Earlier by %s", "Plus tôt de %s"),
    ("Eco", "Éco"),
    ("Enabled", "Activé"),
    ("Enabled: this app's screensaver replaces the TV's, a slow crossfade of pictures with the clock; any key returns to the home screen. Disabled: the TV's default LG screensaver runs. The TV's own auto power-off still applies.", "Activé : l'économiseur de Lumen remplace celui de la TV, un lent fondu d'images avec l'heure ; une touche ramène à l'écran d'accueil. Désactivé : l'économiseur LG de la TV tourne. L'arrêt automatique de la TV s'applique toujours."),
    ("Episodes", "Épisodes"),
    ("Evening and night", "Soir et nuit"),
    ("Evening brightness", "Luminosité du soir"),
    ("Evening starts", "Début du soir"),
    ("Every missing season", "Toutes les saisons manquantes"),
    ("Expert (bright room)", "Expert (pièce claire)"),
    ("Expert (dark room)", "Expert (pièce sombre)"),
    ("Eye Comfort", "Confort visuel"),
    ("Eye Comfort makes the picture warmer. As the TV is set: the schedule leaves it alone. Otherwise it is turned on and off with the parts of the day.", "Le confort visuel rend l'image plus chaude. Comme réglé sur la TV : le programme n'y touche pas. Sinon, il s'allume et s'éteint selon les moments de la journée."),
    ("Eye Comfort: %s", "Confort visuel : %s"),
    ("FILMMAKER", "FILMMAKER"),
    ("Failed", "Échec"),
    ("Fast download", "Téléchargement rapide"),
    ("Favourites", "Favoris"),
    ("Feb", "févr."),
    ("Fetching a wallpaper", "Récupération d'un fond d'écran"),
    ("Film", "Film"),
    ("Films", "Films"),
    ("Films & series", "Films & séries"),
    ("Films & series did not open", "Films & séries ne s'est pas ouvert"),
    ("Films and series, yours or to request", "Films et séries, à toi ou à demander"),
    ("Focus, rows and panels change at once, without sliding, fading or zooming.", "La sélection, les rangées et les panneaux changent d'un coup, sans glisser, fondre ni zoomer."),
    ("Fog", "Brouillard"),
    ("For you", "Pour toi"),
    ("For you row", "Rangée Pour toi"),
    ("Forced", "forcés"),
    ("French audio", "VF"),
    ("Full guide", "Guide complet"),
    ("Game", "Jeu"),
    ("Game Optimizer", "Optimiseur de jeu"),
    ("Gets the newest version of each side app that is on, from Lumen's releases on GitHub (the ones the Homebrew Channel lists), and installs it.", "Récupère la dernière version de chaque appli annexe activée, depuis les versions de Lumen sur GitHub (celles que liste le Homebrew Channel), et l'installe."),
    ("Guide", "Guide"),
    ("Guide over Live TV", "Guide sur la TV en direct"),
    ("HDR Cinema", "HDR Cinéma"),
    ("HDR Effect", "Effet HDR"),
    ("HDR Game", "HDR Jeu"),
    ("HDR Standard", "HDR Standard"),
    ("Hide app names", "Masquer le nom des applis"),
    ("High", "Max."),
    ("Home Screen", "Écran d'accueil"),
    ("Home and Power", "Accueil et allumage"),
    ("Home button opens", "Le bouton Accueil ouvre"),
    ("Home over an app brings up Lumen's dock over it: OK opens an app, Down or a second Home opens Lumen. Off makes Home open Lumen at once.", "Accueil dans une appli affiche le dock de Lumen par-dessus : OK ouvre une appli, Bas ou un second Accueil ouvre Lumen. Désactivé, Accueil ouvre Lumen tout de suite."),
    ("How each part of the day moves to its brightness. At once: it jumps when that part starts. Over a time: it starts at the last part's brightness and changes a little each minute until it gets there. While it changes, a change by hand lasts only a minute.", "Comment chaque moment de la journée atteint sa luminosité. D'un coup : elle saute au début du moment. Progressif : elle part de la luminosité d'avant et change un peu chaque minute jusqu'à l'atteindre. Pendant ce temps, un réglage à la main ne dure qu'une minute."),
    ("How far back the Recent and Recent, with people sources reach, for the wallpaper and the screensaver.", "Jusqu'où remontent les sources Récentes et Récentes, avec des personnes, pour le fond d'écran et l'économiseur."),
    ("How long each picture stays on the screensaver before the next one fades in.", "Combien de temps chaque image reste sur l'économiseur avant que la suivante apparaisse."),
    ("How long the Dock stays over an app with no key pressed. Back always hides it at once.", "Combien de temps le dock reste sur une appli sans touche pressée. Retour le cache toujours tout de suite."),
    ("How many apps a row holds: the dock, and each row of the grid below it. With 7 the tiles are a little smaller, with 5 a little bigger.", "Combien d'applis tient une rangée : le dock, et chaque rangée de la grille en dessous. À 7 les vignettes sont un peu plus petites, à 5 un peu plus grandes."),
    ("Immich photos", "Photos Immich"),
    ("In Immich: Account Settings > API Keys > New API Key, with only album.read, asset.read, asset.view, memory.read, face.read and stack.read. Read-only, so it can only show photos.", "Dans Immich : Paramètres du compte > Clés API > Nouvelle clé API, avec seulement album.read, asset.read, asset.view, memory.read, face.read et stack.read. En lecture seule : elle ne peut que montrer des photos."),
    ("In progress", "En cours"),
    ("In sync", "Synchronisés"),
    ("Inputs", "Entrées"),
    ("Install", "Installer"),
    ("Install the TV scripts first, in Settings > System > TV scripts.", "Installe d'abord les scripts TV, dans Réglages > Système > Scripts TV."),
    ("Install the TV scripts first, in Settings > System > TV scripts. ", "Installe d'abord les scripts TV, dans Réglages > Système > Scripts TV. "),
    ("Intense", "Intense"),
    ("It failed several times and is set aside until Lumen restarts (the log says why).", "Il a échoué plusieurs fois et reste de côté jusqu'au redémarrage de Lumen (le journal dit pourquoi)."),
    ("Jan", "janv."),
    ("Jellyfin address", "Adresse Jellyfin"),
    ("Jul", "juil."),
    ("Jun", "juin"),
    ("Keep at least one source", "Garde au moins une source"),
    ("Keep watching", "Continuer"),
    ("LG Home's app folder is not where the TV scripts look for it. Left alone.", "Le dossier de l'appli LG Home n'est pas là où les scripts TV le cherchent. Rien n'est changé."),
    ("LG data agreements", "Accords de données LG"),
    ("LG's screen recognition: it samples what is on screen, from apps and HDMI alike, to work out what you watch. Off is the private choice.", "La reconnaissance d'écran de LG : elle prélève ce qui est à l'écran, des applis comme du HDMI, pour savoir ce que tu regardes. Désactivé est le choix discret."),
    ("LIST opens Now and Next over Live TV, GUIDE the full guide. Off leaves LIST to the TV, and GUIDE opens Lumen's Guide.", "LIST ouvre Maintenant et ensuite sur la TV en direct, GUIDE le guide complet. Désactivé, LIST revient à la TV et GUIDE ouvre le Guide de Lumen."),
    ("Landscapes", "Paysages"),
    ("Large", "Grand"),
    ("Last 3 months", "3 derniers mois"),
    ("Last 6 months", "6 derniers mois"),
    ("Last input", "Dernière entrée"),
    ("Last month", "Dernier mois"),
    ("Last year", "Dernière année"),
    ("Later by %s", "Plus tard de %s"),
    ("Left and right change category · OK picks or unpicks · Back returns", "Gauche et droite changent de catégorie · OK choisit ou retire · Retour revient"),
    ("Library", "Bibliothèque"),
    ("Light (mood)", "Léger"),
    ("Limit ad tracking", "Limiter le suivi publicitaire"),
    ("Liquid glass", "Verre liquide"),
    ("Live TV", "TV en direct"),
    ("Live TV row", "Rangée TV en direct"),
    ("Living room lights", "Lumières du salon"),
    ("Living room lights: Off", "Lumières du salon : éteintes"),
    ("Living room lights: On (%s)", "Lumières du salon : allumées (%s)"),
    ("Loading…", "Chargement…"),
    ("Looking…", "Recherche…"),
    ("Low", "Min."),
    ("Lumen Native", "Lumen Native"),
    ("Lumen Native stops using the web Lumen's sign-in, until the web Lumen signs in again or you sign in here. The web Lumen stays signed in.", "Lumen Native cesse d'utiliser la connexion du Lumen web, jusqu'à ce que le Lumen web se reconnecte ou que tu te connectes ici. Le Lumen web reste connecté."),
    ("Lumen did not open", "Lumen ne s'est pas ouvert"),
    ("Lumen forgets its Jellyfin sign-in. The Resume row and the Films & series tile go until you sign in again.", "Lumen oublie sa connexion à Jellyfin. La rangée Reprendre et la tuile Films & séries disparaissent jusqu'à ta prochaine connexion."),
    ("Lumen keeps its settings on the TV (/var/lib/homehook/lumen-config.json), shared with the web Lumen. This reads that copy again, replacing the settings here.", "Lumen garde ses réglages sur la TV (/var/lib/homehook/lumen-config.json), en commun avec le Lumen web. Ceci relit cette copie et remplace les réglages d'ici."),
    ("Lumen: the power button and a start after a power cut open Lumen first, before Live TV is drawn. Casting, Wake-on-LAN and HDMI-CEC still go where they ask. Takes effect after the TV restarts.", "Lumen : le bouton d'allumage et un démarrage après une coupure de courant ouvrent Lumen d'abord, avant la TV en direct. Le cast, le Wake-on-LAN et le HDMI-CEC vont toujours où ils le demandent. Prend effet au redémarrage de la TV."),
    ("Mar", "mars"),
    ("Max bitrate", "Débit maximal"),
    ("May", "mai"),
    ("Missing seasons", "Saisons manquantes"),
    ("More in the web Lumen", "Plus dans le Lumen web"),
    ("Move with the arrows · OK to drop · Hold OK for more", "Déplacez avec les flèches · OK pour déposer · Maintenez OK pour plus"),
    ("Music", "Musique"),
    ("Muted", "Muet"),
    ("Needs TV scripts", "Scripts TV requis"),
    ("Never", "Jamais"),
    ("New picture on startup", "Nouvelle image au démarrage"),
    ("Next", "Ensuite"),
    ("Next episode", "Épisode suivant"),
    ("Next episode in", "Épisode suivant dans"),
    ("Night brightness", "Luminosité de nuit"),
    ("Night only", "La nuit seulement"),
    ("Night starts", "Début de la nuit"),
    ("No Lumen build is installed where the TV scripts look for it.", "Aucune version de Lumen n'est installée là où les scripts TV la cherchent."),
    ("No answer from %s", "Pas de réponse de %s"),
    ("No cast listed for this title", "Aucun acteur listé pour ce titre"),
    ("No channels yet. Open Live TV once, then come back.", "Pas encore de chaînes. Ouvre la TV en direct une fois, puis reviens."),
    ("No guide data", "Pas de programme"),
    ("No inputs selected: add some in Settings > Sources", "Aucune entrée choisie : ajoutes-en dans Réglages > Sources"),
    ("No names under the apps on the home screen, not even the one in focus. Settings still shows them.", "Pas de nom sous les applis de l'écran d'accueil, même sous celle sélectionnée. Les Réglages les montrent toujours."),
    ("No plugin gives a catalog", "Aucun plugin ne donne de catalogue"),
    ("No settings backup found on the TV", "Aucune sauvegarde des réglages sur la TV"),
    ("No wallpapers listed in this build", "Aucun fond d'écran dans cette version"),
    ("Normal", "Normale"),
    ("Not available", "Indisponible"),
    ("Not connected", "Non connecté"),
    ("Not found for now", "Introuvable pour l'instant"),
    ("Not in this build", "Absent de cette version"),
    ("Not on a TV", "Pas sur une TV"),
    ("Not on this TV", "Absent de cette TV"),
    ("Not set", "Non défini"),
    ("Not set: no weather. Auto finds your area from your internet connection, which sends your IP address to ipwho.is and can be a few towns off. Or pick a city.", "Non défini : pas de météo. Auto trouve ta région d'après ta connexion internet, ce qui envoie ton adresse IP à ipwho.is et peut se tromper de quelques villes. Ou choisis une ville."),
    ("Not watched yet", "Pas encore vus"),
    ("Nothing found", "Rien trouvé"),
    ("Nothing on the home screen yet.", "Rien sur l'écran d'accueil pour l'instant."),
    ("Nothing picked: the default picture shows.", "Rien de choisi : l'image par défaut s'affiche."),
    ("Nothing to watch tonight", "Rien à voir ce soir"),
    ("Nov", "nov."),
    ("Now", "Maintenant"),
    ("Now and Next", "Maintenant et ensuite"),
    ("Now playing", "En lecture"),
    ("OK adds or removes an item · Hold OK to re-order · Back returns", "OK ajoute ou retire · Maintenez OK pour réorganiser · Retour revient à l'accueil"),
    ("OK keeps it for your picks · Back cancels", "OK la garde pour tes suggestions · Retour annule"),
    ("OK picks up an item · Hold OK or choose Done to finish", "OK saisit un élément · Maintenez OK ou choisissez Terminé"),
    ("OK rates it out of 10 for your picks · Back skips", "OK pour noter sur 10 et affiner tes suggestions · Retour pour passer"),
    ("OK to try again", "OK pour réessayer"),
    ("Oct", "oct."),
    ("Off", "Désactivé"),
    ("Off air", "Hors antenne"),
    ("Off all day", "Désactivé toute la journée"),
    ("Off-peak hours", "Heures creuses"),
    ("Offer the TV's own apps (Live TV, LG Channels, AirPlay, Screen Share, Game Optimizer, TV Settings) in Settings > Apps, so you can add them to the home screen.", "Propose les applis de la TV (TV en direct, LG Channels, AirPlay, Partage d'écran, Optimiseur de jeu, Réglages TV) dans Réglages > Applications, pour les ajouter à l'écran d'accueil."),
    ("On", "Activé"),
    ("On the Resume row, the title in focus shows its picture in place of the wallpaper once the focus rests. Quick: after 0.3 s. Normal: after 0.7 s, so moving along the row at a normal pace never loads one. Off: the wallpaper stays.", "Sur la rangée Reprendre, le titre sélectionné montre son image à la place du fond d'écran quand la sélection s'arrête. Rapide : après 0,3 s. Normale : après 0,7 s, pour qu'un passage à vitesse normale n'en charge aucune. Désactivé : le fond d'écran reste."),
    ("On the home screen, the channel in focus on the Live TV row turns into its live picture after a moment.", "Sur l'écran d'accueil, la chaîne sélectionnée sur la rangée TV en direct devient son image en direct après un instant."),
    ("On this day", "Ce jour-là"),
    ("One app for the Guide over Live TV, Quick Settings on the gear, your screensaver photos over the app you are in, and the Dock on Home. Switch each on or off below. Off removes it from the TV.", "Une appli pour le Guide sur la TV en direct, les réglages rapides sur la roue dentée, tes photos d'économiseur sur l'appli en cours, et le dock sur Accueil. Active ou désactive chacun ci-dessous. Désactivé le retire de la TV."),
    ("Only now and next in the guide data", "Seulement maintenant et ensuite dans le programme"),
    ("Only on the TV", "Seulement sur la TV"),
    ("Open", "Ouvrir"),
    ("Open Films & series in", "Ouvrir Films & séries dans"),
    ("Opens LG's own home screen. The Home button opens Lumen again once you leave it.", "Ouvre l'écran d'accueil de LG. Le bouton Accueil rouvre Lumen une fois que tu le quittes."),
    ("Opens on another of your pictures each time. Off, it opens on the last one it showed.", "S'ouvre chaque fois sur une autre de tes images. Désactivé, il s'ouvre sur la dernière montrée."),
    ("Opens the home screen with sliders for every part of the glass, to try them on the wallpaper. Back leaves it. What you set stays.", "Ouvre l'écran d'accueil avec des curseurs pour chaque partie du verre, à essayer sur le fond d'écran. Retour en sort. Ce que tu règles reste."),
    ("Out on", "Sortie le"),
    ("Over 1 hour", "Sur 1 heure"),
    ("Over 1½ hours", "Sur 1 h 30"),
    ("Over 2 hours", "Sur 2 heures"),
    ("Over 30 minutes", "Sur 30 minutes"),
    ("Partly cloudy", "Partiellement nuageux"),
    ("Pause", "Pause"),
    ("Paused", "En pause"),
    ("Pick which of your Immich photos the home screen shows.", "Choisis lesquelles de tes photos Immich l'écran d'accueil montre."),
    ("Pick your country, then the city below. Until a city is chosen no weather is shown and nothing is fetched.", "Choisis ton pays, puis la ville en dessous. Tant qu'aucune ville n'est choisie, pas de météo affichée et rien n'est récupéré."),
    ("Picture", "Image"),
    ("Pictures", "Images"),
    ("Pictures from the library, or a plain background. Choose wallpaper then picks which ones. Connect Immich in Settings > Immich to use your own photos.", "Des images de la bibliothèque, ou un fond uni. Choisir le fond d'écran dit lesquelles. Connecte Immich dans Réglages > Immich pour utiliser tes photos."),
    ("Pictures from the library, your Immich photos, or a plain background. Choose wallpaper then picks which ones.", "Des images de la bibliothèque, tes photos Immich, ou un fond uni. Choisir le fond d'écran dit lesquelles."),
    ("Pictures look printed on paper rather than lit up: a little darker, a faint cream tint, and light falling from the top left.", "Les images ont l'air imprimées sur papier plutôt qu'éclairées : un peu plus sombres, une légère teinte crème et une lumière venant d'en haut à gauche."),
    ("Plain", "Uni"),
    ("Platforms", "Plateformes"),
    ("Play", "Lecture"),
    ("Play in", "Lire dans"),
    ("Play now", "Lire maintenant"),
    ("Play the channel's sound with the preview, or keep it silent.", "Le son de la chaîne avec l'aperçu, ou le silence."),
    ("Playing", "Lecture"),
    ("Press OK again", "Appuyez encore sur OK"),
    ("Press OK again to uninstall", "Appuyez à nouveau sur OK pour désinstaller"),
    ("Preview in the Guide", "Aperçu dans le Guide"),
    ("Preview on the Live TV row", "Aperçu sur la rangée TV en direct"),
    ("Print look", "Aspect imprimé"),
    ("Privacy", "Confidentialité"),
    ("Quick", "Rapide"),
    ("Quick Connect code %s: type it in Jellyfin, avatar > Quick Connect", "Code Quick Connect %s : tape-le dans Jellyfin, avatar > Quick Connect"),
    ("Quick Connect is off on this server, or it did not answer", "Quick Connect est désactivé sur ce serveur, ou il n'a pas répondu"),
    ("Quick Settings on the gear", "Réglages rapides sur la roue dentée"),
    ("Rain", "Pluie"),
    ("Rain from", "Pluie dès"),
    ("Rate", "Noter"),
    ("Re-order apps", "Réorganiser les apps"),
    ("Re-order channels", "Réorganiser les chaînes"),
    ("Re-order sources", "Réorganiser les sources"),
    ("Recent", "Récents"),
    ("Recent photos from", "Photos récentes depuis"),
    ("Recent, with people", "Récentes, avec des personnes"),
    ("Recently added", "Ajoutés récemment"),
    ("Reduce motion", "Réduire les animations"),
    ("Region", "Région"),
    ("Remove from Home Screen", "Retirer de l'accueil"),
    ("Request", "Demander"),
    ("Request it?", "Le demander ?"),
    ("Requested", "Demandé"),
    ("Restart", "Redémarrer"),
    ("Restart the TV now", "Redémarrer la TV maintenant"),
    ("Restarting the TV", "Redémarrage de la TV"),
    ("Restore", "Restaurer"),
    ("Restore settings from the TV", "Restaurer les réglages depuis la TV"),
    ("Results", "Résultats"),
    ("Resume", "Reprendre"),
    ("Resume picture", "Image de Reprendre"),
    ("Right now", "Tout de suite"),
    ("Save", "Enregistrer"),
    ("Screen off", "Écran éteint"),
    ("Screensaver", "Économiseur d'écran"),
    ("Screensaver over apps", "Économiseur sur les applis"),
    ("Search", "Rechercher"),
    ("Searching…", "Recherche…"),
    ("Season", "Saison"),
    ("Seerr, the picks server and the new seasons are still set in the web Lumen: this opens its Settings on that page.", "Seerr, le serveur de suggestions et les nouvelles saisons se règlent encore dans le Lumen web : ceci ouvre ses Réglages sur cette page."),
    ("Select all", "Tout choisir"),
    ("Send", "Envoyer"),
    ("Sep", "sept."),
    ("Series", "Séries"),
    ("Server address", "Adresse du serveur"),
    ("Set aside", "Mis de côté"),
    ("Set the Jellyfin address first", "Indique d'abord l'adresse Jellyfin"),
    ("Set up", "Configurer"),
    ("Set up Immich", "Configurer Immich"),
    ("Set up Immich first, in Settings > Immich", "Configure d'abord Immich, dans Réglages > Immich"),
    ("Sets the TV's brightness at the start of the day, the evening and the night, and Eye Comfort if you choose. It works while Lumen is closed, and needs the TV scripts (Settings > System). A change by hand stays until the next part of the day. Turn off anything else that sets the brightness on a timer, such as Home Assistant, so the two do not fight.", "Règle la luminosité de la TV au début du jour, du soir et de la nuit, et le confort visuel si tu veux. Marche même Lumen fermé, et demande les scripts TV (Réglages > Système). Un réglage à la main tient jusqu'au moment suivant. Coupe tout autre réglage de luminosité programmé, comme Home Assistant, pour que les deux ne se contredisent pas."),
    ("Settings", "Réglages"),
    ("Settings restored from the TV", "Réglages restaurés depuis la TV"),
    ("Short (mood)", "Court"),
    ("Show", "Afficher"),
    ("Show AM or PM beside the time when the clock is 12-hour.", "Affiche AM ou PM à côté de l'heure quand l'horloge est en 12 h."),
    ("Show recents indicator", "Indicateur des applis ouvertes"),
    ("Show system apps", "Afficher les apps système"),
    ("Showers", "Averses"),
    ("Shows a code. In Jellyfin on your phone, open your avatar > Quick Connect and type it: Lumen is then signed in, with no password typed on the TV.", "Affiche un code. Dans Jellyfin sur ton téléphone, ouvre ton avatar > Quick Connect et tape-le : Lumen est alors connecté, sans mot de passe tapé sur la TV."),
    ("Shows another of your pictures every 30 seconds to 60 minutes.", "Affiche une autre de tes images toutes les 30 secondes à 60 minutes."),
    ("Side apps", "Applis annexes"),
    ("Sign in to Jellyfin in Settings > Films & series", "Connecte-toi à Jellyfin dans Réglages > Films et séries"),
    ("Sign in with Quick Connect", "Se connecter avec Quick Connect"),
    ("Sign out of Jellyfin", "Se déconnecter de Jellyfin"),
    ("Signed in to Jellyfin", "Connecté à Jellyfin"),
    ("Signed in with the web Lumen's sign-in. OK signs Lumen Native in on its own with Quick Connect, so it keeps working when the web Lumen signs out.", "Connecté avec la connexion du Lumen web. OK connecte Lumen Native par lui-même avec Quick Connect, pour qu'il marche encore si le Lumen web se déconnecte."),
    ("Signed in. Your films and series in progress show on the home screen, and Films & series opens your library.", "Connecté. Tes films et séries en cours s'affichent sur l'écran d'accueil, et Films & séries ouvre ta bibliothèque."),
    ("Signed out of Jellyfin", "Déconnecté de Jellyfin"),
    ("Skip intro", "Passer l’intro"),
    ("Sleep", "Veille"),
    ("Slow: few sources", "Lent : peu de sources"),
    ("Small", "Petit"),
    ("Snow", "Neige"),
    ("Sound", "Son"),
    ("Sound, picture and backlight over any app, on the gear button. In Lumen the gear opens Control Center. Off gives the gear back to LG.", "Son, image et rétroéclairage sur toute appli, avec le bouton roue dentée. Dans Lumen, la roue ouvre le Centre de contrôle. Désactivé rend la roue à LG."),
    ("Sources", "Sources"),
    ("Space", "Espace"),
    ("Speaker", "Enceinte"),
    ("Sports", "Sport"),
    ("Standard", "Standard"),
    ("Start on the home screen after", "Démarrer sur l'accueil après"),
    ("Starts at %s", "Commence à %s"),
    ("Starts the screensaver when the home screen has been left alone this long. The TV's own screensaver timer still covers everything else.", "Lance l'économiseur quand l'écran d'accueil est resté sans touche aussi longtemps. Le minuteur d'économiseur de la TV couvre toujours le reste."),
    ("Still checking the TV", "Vérification de la TV en cours"),
    ("Still there?", "Tu es toujours là ?"),
    ("Still working on the last change. Try again when it finishes.", "Le dernier changement est encore en cours. Réessaie quand il est fini."),
    ("Stop LG tracking services", "Arrêter les services de pistage LG"),
    ("Stops LG's log uploaders, suggestion and screen recognition services, and stops them again at each start. Frees about 10 MB. LG's ad service stays, as some streaming apps wait for it.", "Arrête les envois de journaux, les suggestions et la reconnaissance d'écran de LG, et les arrête à nouveau à chaque démarrage. Libère environ 10 Mo. Le service pub de LG reste, certaines applis de streaming l'attendent."),
    ("Storm", "Orage"),
    ("Subtitles", "Sous-titres"),
    ("System", "Système"),
    ("TV Settings", "Réglages TV"),
    ("TV scripts", "Scripts TV"),
    ("TV scripts installed", "Scripts TV installés"),
    ("Take out of Folder", "Sortir du dossier"),
    ("Test connection", "Tester la connexion"),
    ("Testing", "Test en cours"),
    ("That API key has characters an Immich key never has", "Cette clé API a des caractères qu'une clé Immich n'a jamais"),
    ("The Quick Connect code ran out", "Le code Quick Connect a expiré"),
    ("The TV did not say.", "La TV n'a rien dit."),
    ("The TV kept the app", "La TV a gardé l'appli"),
    ("The TV reads what it opens at power-on only when it starts. This restarts it now.", "La TV ne lit ce qu'elle ouvre à l'allumage qu'au démarrage. Ceci la redémarre maintenant."),
    ("The TV's backlight through the day, from 0 to 100.", "Le rétroéclairage de la TV pendant la journée, de 0 à 100."),
    ("The TV's backlight through the evening, from 0 to 100.", "Le rétroéclairage de la TV pendant la soirée, de 0 à 100."),
    ("The TV's backlight through the night, from 0 to 100.", "Le rétroéclairage de la TV pendant la nuit, de 0 à 100."),
    ("The TV's own setting: apps are asked not to use its advertising ID to profile you.", "Le réglage de la TV : on demande aux applis de ne pas utiliser son identifiant publicitaire pour te profiler."),
    ("The address should look like http://192.0.2.20:8096, with no path", "L'adresse doit ressembler à http://192.0.2.20:8096, sans chemin"),
    ("The address should look like http://192.168.1.10:2283, with no path", "L'adresse doit ressembler à http://192.168.1.10:2283, sans chemin"),
    ("The app did not open", "L'appli ne s'est pas ouverte"),
    ("The glass bends the picture behind it at its edges, with a faint colour fringe, on the app bar and every glass button.", "Le verre courbe l'image derrière lui sur ses bords, avec une légère frange colorée, sur la barre d'applis et chaque bouton en verre."),
    ("The key from Immich", "La clé venant d'Immich"),
    ("The most the player asks of the server each second. Auto: the file as it is. Lower it if a film stops to load over Wi-Fi: the server then sends a lighter copy.", "Le plus que le lecteur demande au serveur chaque seconde. Auto : le fichier tel quel. Baisse-le si un film s'arrête pour charger en Wi-Fi : le serveur envoie alors une copie plus légère."),
    ("The next few hours of weather on the screensaver, at the bottom between the clock and the date. Small: the next 6 hours. Large: the weather now with today's high and low, and the next 7 hours with the chance of rain. Needs a Weather city.", "La météo des prochaines heures sur l'économiseur, en bas entre l'heure et la date. Petit : les 6 prochaines heures. Grand : le temps actuel avec le max. et le min. du jour, et les 7 prochaines heures avec le risque de pluie. Demande une ville météo."),
    ("The next few hours of weather, above the dock on the left. Small: the next 6 hours. Large: the weather now with today's high and low, and the next 7 hours with the chance of rain. Needs a Weather city.", "La météo des prochaines heures, au-dessus du dock à gauche. Petit : les 6 prochaines heures. Grand : le temps actuel avec le max. et le min. du jour, et les 7 prochaines heures avec le risque de pluie. Demande une ville météo."),
    ("The picture's title and artist at the bottom right.", "Le titre et l'artiste de l'image, en bas à droite."),
    ("The plugin", "Le plugin"),
    ("The plugin did not answer", "Le plugin n'a pas répondu"),
    ("The scripts Lumen runs on the TV as root: the Home button watcher, Home and Power, and Privacy. They ship inside Lumen; this copies this build's into place and restarts them. Needs the Homebrew Channel with root.", "Les scripts que Lumen lance en root sur la TV : la surveillance du bouton Accueil, Accueil et allumage, et Confidentialité. Ils viennent avec Lumen ; ceci met en place ceux de cette version et les relance. Demande le Homebrew Channel avec le root."),
    ("The server answered, but it refused the API key", "Le serveur a répondu, mais il a refusé la clé API"),
    ("The server did not answer", "Le serveur n'a pas répondu"),
    ("The web Lumen did not open", "Le Lumen web ne s'est pas ouvert"),
    ("This TV didn't accept that sound mode", "Cette TV n'a pas accepté ce mode de son"),
    ("This TV has no node to change them safely. ", "Cette TV n'a pas node pour les changer sans risque. "),
    ("This TV has no node to write the start-up file safely.", "Cette TV n'a pas node pour écrire le fichier de démarrage sans risque."),
    ("This TV has no such setting", "Cette TV n'a pas ce réglage"),
    ("This TV's /etc/hosts cannot be written, so nothing can be blocked. ", "Le /etc/hosts de cette TV ne peut pas être écrit : rien ne peut être bloqué. "),
    ("This TV's app manager cannot be made to read a replacement Home app, so this cannot work here.", "Le gestionnaire d'applis de cette TV ne peut pas lire une autre appli d'accueil : ça ne peut pas marcher ici."),
    ("This TV's start-up file has no table of power-on apps, so this cannot work here.", "Le fichier de démarrage de cette TV n'a pas de table des applis à l'allumage : ça ne peut pas marcher ici."),
    ("This TV's start-up service does not read a replacement file, so this cannot work here.", "Le service de démarrage de cette TV ne lit pas de fichier de remplacement : ça ne peut pas marcher ici."),
    ("This build has no TV scripts in it", "Cette version n'a pas de scripts TV"),
    ("This cannot play here", "Lecture impossible ici"),
    ("This title is not in the library", "Ce titre n'est pas dans la bibliothèque"),
    ("Tick the seasons to request", "Coche les saisons à demander"),
    ("Time on each picture", "Durée de chaque image"),
    ("Timing", "Décalage"),
    ("To approve", "À approuver"),
    ("Today's date and the temperature at the top left. The temperature needs a Weather city in Settings > Region; it comes from open-meteo.com.", "La date du jour et la température en haut à gauche. La température demande une ville météo dans Réglages > Région ; elle vient d'open-meteo.com."),
    ("Tonight?", "Ce soir ?"),
    ("Trailer", "Bande-annonce"),
    ("Turn on a catalog plugin in Settings > Plugins", "Active un plugin de catalogue dans Réglages > Plugins"),
    ("Turns the TV's backlight down while the screensaver shows, and back up when you press a key.", "Baisse le rétroéclairage de la TV pendant l'économiseur, et le remonte quand tu appuies sur une touche."),
    ("Type a title", "Tape un titre"),
    ("Type the API key first", "Tape d'abord la clé API"),
    ("Type the server address first", "Tape d'abord l'adresse du serveur"),
    ("Uninstall App", "Désinstaller l'app"),
    ("Uninstalled", "Désinstallée"),
    ("Unknown", "Inconnu"),
    ("Up to date", "À jour"),
    ("Update", "Mettre à jour"),
    ("Update 1 app", "Mettre à jour 1 appli"),
    ("Update side apps", "Mettre à jour les applis annexes"),
    ("Update {n} apps", "Mettre à jour {n} applis"),
    ("Very dim", "Très atténuée"),
    ("Vivid", "Vif"),
    ("Wallpaper", "Fond d'écran"),
    ("Wallpaper captions", "Légendes du fond d'écran"),
    ("Wallpaper pictures", "Images du fond d'écran"),
    ("Wallpaper type", "Type de fond d'écran"),
    ("Watched", "Vu"),
    ("Weather city", "Ville météo"),
    ("Weather country", "Pays météo"),
    ("Weather widget", "Widget météo"),
    ("Web Lumen", "Lumen web"),
    ("What the screensaver shows. Wallpaper pictures: the pictures picked in Wallpaper > Choose wallpaper. Immich photos: photos from your Immich server.", "Ce que montre l'économiseur. Images du fond d'écran : celles choisies dans Fond d'écran > Choisir le fond d'écran. Photos Immich : des photos de ton serveur Immich."),
    ("When the TV turns on", "À l'allumage de la TV"),
    ("When the day brightness is set.", "Quand la luminosité de jour est réglée."),
    ("When the evening brightness is set.", "Quand la luminosité du soir est réglée."),
    ("When the night brightness is set. It holds until the day starts again.", "Quand la luminosité de nuit est réglée. Elle tient jusqu'au début du jour."),
    ("Where a title plays. Web Lumen: its player, as until now. Lumen Native: its own player, still being checked on the TV.", "Où un titre se lit. Lumen web : son lecteur, comme jusqu'ici. Lumen Native : son propre lecteur, encore en cours de vérification sur la TV."),
    ("Where the Films & series tile, « Ce soir ? » and the Films & series launches open. Web Lumen: its screens, as until now. Lumen Native: its own screens, still being checked on the TV.", "Où s'ouvrent la tuile Films & séries, « Ce soir ? » et les lancements vers Films & séries. Lumen web : ses écrans, comme jusqu'ici. Lumen Native : ses propres écrans, encore en cours de vérification sur la TV."),
    ("Which Immich photos the screensaver shows. Pick several and it mixes them.", "Quelles photos Immich l'économiseur montre. Choisis-en plusieurs et il les mélange."),
    ("Which app LG's own Home routes open: the Home button, Exit, and Back out of an app. Web Lumen: OK moves them to this Lumen. Lumen's LG Home button still opens LG Home.", "L'appli qu'ouvrent les chemins vers l'accueil de LG : le bouton Accueil, Exit, et Retour depuis une appli. Lumen web : OK les passe à ce Lumen. Le bouton LG Home de Lumen ouvre toujours LG Home."),
    ("Which picture?", "Quelle qualité ?"),
    ("Withdrawn", "Retirés"),
    ("Withdraws LG's optional agreements: screen recognition, ads based on what you watch, personalised ads, ad cookies, sharing with data partners, extra usage data, remote diagnostics and marketing. Voice and the terms of use stay. OK again puts back what was there before.", "Retire les accords facultatifs de LG : reconnaissance d'écran, pubs selon ce que tu regardes, pubs personnalisées, cookies publicitaires, partage avec des partenaires, données d'usage en plus, diagnostic à distance et marketing. La voix et les conditions d'utilisation restent. OK à nouveau remet ce qu'il y avait avant."),
    ("Working", "En cours…"),
    ("You finished", "Tu viens de finir"),
    ("Your Immich server as you would open it in a browser at home: scheme, address and port, for example http://192.168.1.10:2283.", "Ton serveur Immich comme tu l'ouvrirais dans un navigateur à la maison : schéma, adresse et port, par exemple http://192.168.1.10:2283."),
    ("Your Jellyfin server as you would open it in a browser at home: scheme, address and port, for example http://192.0.2.20:8096.", "Ton serveur Jellyfin comme tu l'ouvrirais dans un navigateur à la maison : schéma, adresse et port, par exemple http://192.0.2.20:8096."),
    ("Your rating", "Ta note"),
    ("Your screensaver photos over the app you are watching, so after a key the app is where you left it. Off opens Lumen's own screensaver instead.", "Tes photos d'économiseur sur l'appli que tu regardes : après une touche, l'appli est là où tu l'as laissée. Désactivé ouvre plutôt l'économiseur de Lumen."),
    ("ends at", "fin à"),
    ("ends at %s", "fin à %s"),
    ("in {h} hr {m} min", "dans {h} h {m} min"),
    ("in {n} hr", "dans {n} h"),
    ("in {n} min", "dans {n} min"),
    ("seasons", "saisons"),
    ("sources", "sources"),
    ("volume {n}", "volume {n}"),
    ("{h} hr {m} min left", "encore {h} h {m} min"),
    ("{name} is not answering", "{name} ne répond pas"),
    ("{n} Mb/s", "{n} Mb/s"),
    ("{n} given", "{n} donnés"),
    ("{n} hr", "{n} h"),
    ("{n} hr left", "encore {n} h"),
    ("{n} min", "{n} min"),
    ("{n} min left", "encore {n} min"),
    ("{n} pictures picked.", "{n} images choisies."),
    ("{n} sources", "{n} sources"),
    ("{n} still running.", "{n} tournent encore."),
];
// END FR

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_the_tv_and_a_choice_overrides_it() {
        // the tests never call choose: they run side by side and the others read English
        assert!(!wants_french("auto", "en-GB"));
        assert!(wants_french("auto", "fr-FR"));
        assert!(wants_french("", "fr_CA"));
        assert!(!wants_french("en", "fr-FR"));
        assert!(wants_french("fr", "en-US"));
        assert!(!wants_french("de", "fr-FR"));
        assert!(!wants_french("auto", ""));
    }

    #[test]
    fn the_table_is_sorted_once_per_key_so_a_lookup_finds_every_row() {
        for pair in FR.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{:?} then {:?}", pair[0].0, pair[1].0);
        }
        for (en, out) in FR {
            assert_eq!(fr(en), Some(*out));
            assert_eq!(en.matches("{n}").count(), out.matches("{n}").count(), "{en}");
            assert_eq!(en.matches("%s").count(), out.matches("%s").count(), "{en}");
        }
    }

    #[test]
    fn the_date_reads_as_the_web_page_does_in_french() {
        assert_eq!(date_fr(1, 30, 10), "lundi 30 novembre");
        assert_eq!(date_fr(0, 1, 7), "dimanche 1 août");
        assert_eq!(short_day_fr(3), "mer.");
    }

    // Every text marked with t("…"), t_as("…"), tn("…"), ts("…") or later("…") in the source has its French row.
    #[test]
    fn every_text_shown_has_its_french() {
        let keys = keys_in_source();
        assert!(keys.len() > 100, "the scan found {}", keys.len());
        let missing: Vec<&String> = keys.iter().filter(|k| fr(k).is_none()).collect();
        assert!(missing.is_empty(), "no French for {missing:#?}");
    }

    pub fn keys_in_source() -> Vec<String> {
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        let mut keys = Vec::new();
        // the screens' own folders too (films/, player/)
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("i18n.rs") {
                    keys_in(&std::fs::read_to_string(&path).unwrap(), &mut keys);
                }
            }
        }
        keys.sort();
        keys.dedup();
        keys
    }

    fn keys_in(source: &str, keys: &mut Vec<String>) {
        let code = source.split("#[cfg(test)]").next().unwrap_or("");
        for call in ["t(\"", "t_as(\"", "tn(\"", "ts(\"", "later(\""] {
            let mut rest = code;
            while let Some(at) = rest.find(call) {
                let before = rest[..at].chars().next_back();
                rest = &rest[at + call.len()..];
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let mut key = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => key.push('\n'),
                            Some(other) => key.push(other),
                            None => {}
                        },
                        _ => key.push(c),
                    }
                }
                keys.push(key);
            }
        }
    }
}
