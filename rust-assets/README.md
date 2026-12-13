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
  avec les brosses d’un déclencheur ;
- scripts de shaders Q3 : image de base, ciel, transparence, test alpha ;
- images TGA, PNG et JPG, essayées dans l’ordre de DarkPlacesRM, avec le
  canal alpha d’un fichier `<nom>_alpha.jpg` ; lightmaps internes ou
  externes (`maps/<carte>/lm_NNNN`).

`cargo run --release -p rexuiz-assets --bin rexuiz-check [RÉPERTOIRE...]`
charge toutes les cartes et indique les textures manquantes, les surfaces
invalides, la présence d’un ciel et les modèles d’entités chargés. Sans argument, il monte `~/Rexuiz/data` puis `~/.rexuiz/data`.
Le code de sortie vaut 1 si une carte ne se charge pas.
