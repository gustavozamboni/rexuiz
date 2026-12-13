# Lecture des données Rexuiz en Rust

`rexuiz-assets` lit les données du jeu sans dépendre d’un moteur de rendu :

- système de fichiers virtuel : les PK3 d’un répertoire sont montés dans
  l’ordre alphabétique, un PK3 plus tardif remplace un plus ancien, et les
  fichiers libres du répertoire passent avant les archives. Un répertoire
  monté ensuite (`~/.rexuiz/data`) remplace le précédent. Les noms sont
  comparés sans tenir compte de la casse, comme dans DarkPlacesRM ;
- cartes Quake 3 (IBSP 46) : surfaces, maillages, patchs de Bézier
  (8 segments par section), entités, visibilité par cluster, grille de
  lumière (pas de 64×64×128 ou clé `gridsize` du worldspawn) ;
- modèles MD3 (première image), avec le fichier `<modèle>_0.skin` s’il
  existe. Les objets et armes des entités utilisent les modèles par défaut
  de `1vs1/qcsrc` (`items.rs`) ; les cvars `sv_model_*` ne sont pas lues ;
- ciel : six images `<base>_rt … _dn` du `skyparms` d’un shader, sinon de la
  clé `sky` du worldspawn sous `env/` ;
- collisions : brosses solides du monde et triangles des patchs courbes
  (`collision.rs`), traversés par une boîte comme dans
  `CM_TraceThroughBrush` de Quake 3 (écart de 1/32 unité). Le masque de
  contenu choisit les brosses : `CONTENTS_PLAYERCLIP` en plus pour un
  joueur. Les objets tombent ainsi aussi sur les courbes. Le même module
  donne le contenu d’un point (liquides) et teste le contact d’une boîte
  avec les brosses d’un déclencheur. `add_box` ajoute une boîte, par
  exemple un joueur avec `CONTENTS_BODY` ;
- modèles squelettiques des joueurs (`skeletal.rs`) : ZYM et DPM, reconnus
  par leurs premiers octets comme dans DarkPlacesRM (Rexuiz livre des DPM
  nommés `.zym`), avec `<modèle>_0.skin` et les animations de
  `<modèle>.framegroups` (« première nombre fps boucle »). Les poses sont
  interpolées entre deux images ; les normales sont recalculées à chaque
  pose. `attach` place un modèle dans un os, comme `setattachment` ;
- couleurs des joueurs (`colormap.rs`) : couches `<image>_shirt` et
  `<image>_pants` ajoutées à la texture avec les couleurs de
  `gfx/colormap_palette.lmp`, comme `CL_SetEntityColormapColors`. Le
  numéro porte la chemise dans les 4 bits hauts et le pantalon dans les
  4 bits bas (`_cl_color` 102 par défaut, `17 × (équipe − 1)` en équipe).
  Les couleurs sont cuites dans la texture avant l’éclairage, alors que le
  moteur les ajoute après : seuls les texels plus clairs que le blanc
  diffèrent ;
- scripts de shaders Q3 : image de base, ciel, transparence, test alpha ;
- images TGA, PNG et JPG, essayées dans l’ordre de DarkPlacesRM, avec le
  canal alpha d’un fichier `<nom>_alpha.jpg`. Un nom sans répertoire (skins
  des joueurs) est cherché dans `override/`, puis `textures/`, puis tel
  quel, comme `imageformats_nopath`. Lightmaps internes ou
  externes (`maps/<carte>/lm_NNNN`).

`cargo run --release -p rexuiz-assets --bin rexuiz-check [RÉPERTOIRE...]`
charge toutes les cartes et indique les textures manquantes, les surfaces
invalides, la présence d’un ciel et les modèles d’entités chargés. Sans argument, il monte `~/Rexuiz/data` puis `~/.rexuiz/data`.
Il charge aussi chaque modèle `models/player/*.zym` et ses textures
(détail de chacun avec `REXUIZ_CHECK_VERBOSE=1`).
Le code de sortie vaut 1 si une carte ne se charge pas.
