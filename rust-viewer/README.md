# Visionneuse de cartes Rexuiz

`cargo run --release -p rexuiz-viewer -- [CARTE] [--data RÉPERTOIRE]... [--no-vsync] [--no-culling] [--camera X Y Z LACET TANGAGE]`

Sans `--data`, la visionneuse monte `~/Rexuiz/data` puis `~/.rexuiz/data`.
Une carte absente de ces données mais téléchargée depuis un serveur est
cherchée dans le sous-répertoire `dlcache` : seul le PK3 qui la contient
est monté (par exemple `chronic_nex`).
`--no-vsync` affiche le plus d’images possible pour mesurer les FPS, qui
apparaissent dans le titre de la fenêtre avec le nombre de triangles
dessinés. `--no-culling` démarre sans le culling par visibilité.
`--benchmark` mesure comme la commande `timerefresh` de DarkPlacesRM :
128 images à la position de la caméra en tournant de 0 à 360°, trois fois.
`--picmip N`, `--picmip-world N`, `--no-lightmaps` et `--no-sky` reprennent
`gl_picmip`, `gl_picmip_world`, `mod_q3bsp_nolightmaps` et `r_sky` ; `--low`
les règle comme une configuration basse (4, 16, sans lightmaps ni ciel).
`--camera` place la caméra à une position fixe (unités Quake, angles en
degrés) au lieu du premier point d’apparition, pour des vues reproductibles.

Commandes, selon la position des touches (ZQSD sur AZERTY, WASD sur QWERTY) :
clic pour capturer la souris, Échap pour la libérer. La visionneuse démarre
à pied depuis un point d’apparition, avec la physique du jeu : Espace pour
sauter, C (ou Ctrl) pour s’accroupir. F passe en vol à travers les murs et
revient à pied ; en vol, Espace et C montent et descendent, Maj accélère.
Avec `--camera` ou `--benchmark`, elle démarre en vol. O change le facteur de surbrillance
(×2 par défaut, puis ×4 et ×1), L affiche l’éclairage seul, V active ou
désactive le culling par visibilité, T passe à la troisième personne.

Un joueur se tient à chaque point d’apparition (`info_player_*`) et joue
son animation de repos. En troisième personne, votre propre modèle suit les
règles de `player_body_animation_update` (`body.qc`) : course, pas de côté,
marche arrière, saut, accroupi. Le modèle par défaut est celui de
`_cl_playermodel`, `models/player/marine.zym` ; `--player-model CHEMIN` en
choisit un autre et `--no-players` les retire. `--benchmark` n’en place
pas, pour rester comparable à une partie vide. Les joueurs des points
d’apparition d’équipe (`info_player_team1` à `4`) portent les couleurs
rouge, bleue, jaune ou rose ; les autres, `_cl_color` 102. Chacun tient
le fusil à pompe (on apparaît avec le laser et le fusil) dans l’os
`bip01 r hand`, comme `weapon_model_attach_to_player` : modèle
`models/weapons/o_<arme>.md3` s’il existe, sinon `v_<arme>.md3`.
`--player-weapon NOM` choisit l’arme (`laser`, `nex`, `rocketlauncher`…).
Ces joueurs sont solides : une boîte de joueur (`PL_MIN`/`PL_MAX`, contenu
`CONTENTS_BODY`) arrête la marche et porte celui qui monte dessus, comme
`SUPERCONTENTS_BODY` dans le moteur ; les objets lâchés passent au
travers. Le point d’apparition où vous démarrez reste libre. Les poses sont calculées sur
le processeur, au plus 60 fois par seconde et seulement pour les joueurs
visibles.

Le rendu utilise wgpu (Vulkan, Metal ou DirectX 12). Il dessine le ciel,
les objets et armes des entités (éclairés par la grille de lumière) et ne
garde que les surfaces visibles depuis le cluster de la caméra. Les objets
tombent jusqu’au sol comme dans `item_drop_to_floor` (sauf `spawnflags` 1)
et les armes et bonus marqués `MF_ROTATE` tournent à 100° par seconde. Les
shaders animés gèrent `tcMod scroll`, `scale`, `rotate`, `transform` et
`animMap` sur l’étage qui porte l’image.

La marche reprend `physics_player_frame` et `physics_move` de
`1vs1/qcsrc/client-server/physics.qc` avec les valeurs de
`1vs1/cfg/physics.in` (vitesse 400, en l’air 220, gravité 800, saut 300,
marche de 34 unités, frottement 7, boîte de joueur ±16 × −24..45, yeux à
35 unités, 15 accroupi). Le pas de physique ne dépasse pas 1/125 s. Ne sont
repris : la nage (eau, lave et slime ralentissent, Espace remonte, la vue
oriente la nage, sortie de l’eau sur un rebord), les téléporteurs
(`trigger_teleport`, vitesse conservée, 0,1 s sans contrôle) et les jump
pads (`trigger_push`, formule de `trigger_push_calculate_velocity` gardée
telle quelle). Les `func_wall` bloquent comme le monde. Les éléments mobiles
suivent `func.qc` (`movers.rs`) : portes coulissantes et pivotantes
(`func_door`, `func_door_rotating`, ouvertes à l’approche, liées quand elles
se touchent), ascenseurs (`func_plat`), boutons (`func_button`),
`func_rotating`, `func_bobbing`, et `trigger_multiple`/`trigger_once` qui
activent leurs cibles. Ils portent et poussent le joueur ; une porte
bloquée repart en sens inverse. Le titre de la fenêtre indique le mode
(« walking » ou « flying »).

Échelles (`func_ladder`, `func_ladder_touch`) : en l’air, sur une échelle,
la gravité disparaît, le frottement du sol s’applique et la direction du
regard fait monter ou descendre ; Espace ajoute la vitesse de saut. Au sol
on marche normalement, comme en QuakeC : on monte en sautant sur l’échelle.

Santé (`health.rs`, valeurs de `1vs1/cfg/player.in`) : 150 points au
départ, 0 d’armure ; la santé redescend vers 100 (10 % de l’écart par
seconde, après 10 s) et remonte vers 100 après une blessure (après 5 s).
L’armure absorbe 60 % des dégâts. Dégâts repris : `trigger_hurt` (1000 par
défaut, une fois par seconde au plus), lave (4 par dixième de seconde et
par niveau d’immersion), slime (2), noyade (5 toutes les demi-secondes
après 12 s sous l’eau), chute (5 % de la vitesse perdue au-delà de 1000,
50 au plus) et portes ou ascenseurs écrasants (`dmg`, 10000 pour les
indicateurs d’écrasement) à chaque pas bloqué. Mort, la vue tombe au sol,
votre modèle joue l’animation de mort et vous réapparaissez 2 s plus tard
(`g_forced_respawn`, `g_respawn_delay`) à votre point d’apparition. Le
titre de la fenêtre affiche la santé et l’armure. En vol, rien ne blesse.

Objets (`pickups.rs`, `item_give_to` et `1vs1/cfg/pickup.in`) : on
ramasse un objet en touchant sa boîte. Santé (5, 25, 50, 100) et armure
(5, 25, 50, 100) s’ajoutent jusqu’à 999 puis redescendent vers 100 ;
munitions (cartouches 15, roquettes 25, cellules 50) ; une arme s’ajoute
avec ses munitions ; un bonus ajoute 30 s (`g_powerup_addition 1`). L’objet
disparaît puis revient après `g_pickup_respawntime_*` (15 à 30 s, 120 s
± 10 pour les bonus). On démarre avec le laser, le fusil à pompe et 40
cartouches. Le titre affiche santé, armure, munitions, nombre d’armes et
bonus ; chaque objet ramassé s’affiche dans le terminal. Pas repris : les
clés, le champignon, les objets liés en équipe, l’effet des bonus (ils se
décomptent seulement) et `item_bullets` (modèle `.mdl`).

Tir (`weapons.rs`, d’après `server/weapon/laser.qc` et `shotgun.qc`) : clic
gauche pour tirer, clic droit pour le tir secondaire (rafale de 3 au fusil
à pompe, retour à l’arme précédente au laser), touches 1 à 9 (rangée du
haut) et molette pour changer d’arme. Seuls le laser, le fusil à pompe et
le lance-roquettes tirent. Comme dans `weapon_setup_shotdir`, le tir part 14 unités devant
les yeux, décalé à droite et vers le bas par le tag `shot` de
`models/weapons/h_<arme>.dpm`, et vise le point sous le réticule. Les
projectiles du laser sont dessinés avec `models/laser.mdl` (un MD3 malgré
son extension), tourné dans le sens du vol ; son cœur `deformVertexes
autosprite` fait face à la caméra (`shots.rs`, au plus 16 projectiles
affichés à la fois). Ajout de la visionneuse : la traînée du modèle
s’allonge vers l’arme pour montrer la trajectoire, jusqu’à 400 unités ;
`--laser-trace N` change cette longueur et `--laser-trace 0` garde l’aspect
du jeu.
Le lance-roquettes (touche 9, à ramasser sur la carte ; `weapon/rocketlauncher.qc`,
valeurs de `weapons.in`) tire une roquette à 850 unités/s pour 5
roquettes, une fois par appui. Tant que le clic gauche reste appuyé, la
dernière roquette tourne vers le réticule (90°/s au plus, après 0,15 s).
Le clic droit fait exploser en vol les roquettes âgées d’au moins 0,2 s,
tant que la dernière tirée vole encore. Explosion : 105 de dégâts au
centre, 40 au bord d’un rayon de 150, force 600. La roquette est dessinée
avec `models/rocket.md3` à deux fois sa taille, et laisse la traînée
`TR_ROCKET`. Une roquette a 40 points de vie : une explosion proche la
pousse quatre fois plus fort qu’un joueur et peut la faire exploser à son
tour, à l’étape suivante. Vos tirs ne touchent pas vos roquettes
directement (`g_projectile_use_clipgroup 1`), seules les explosions le
font.

Les effets viennent du fichier `effectinfo.txt` du jeu, lu par
`particles.rs` avec les règles de `cl_particles.c` (compteurs par bloc,
traînées espacées par `trailspacing`, blocs `underwater` et
`notunderwater`) et dessinés avec `particles/particlefont.tga`. Un
impact de laser produit `laser_impact`, une roquette `rocket_explode`.
Chaque plomb du fusil qui touche un mur produit `shotgun_impact` :
poussière sombre mélangée par alpha qui tourne sur elle-même, et
étincelles qui retombent. Ses `count 0.2` et `count 0.5` s’additionnent
d’un plomb à l’autre comme dans le moteur. Les deux effets reculent selon
la normale du mur (`effect_impact_read`). Leurs blocs `type decal` laissent
une marque (`decals.rs`) : placée comme `CL_SpawnDecalParticleForPoint`,
posée à plat sur le mur, elle assombrit ce qu’elle couvre et s’efface après
`cl_decals_time` (20 s) en `cl_decals_fadetime` (1 s). Les particules
avec `bounce` rebondissent sur les murs et les sols
(`cl_particles_collisions 1`), et `liquidfriction` les freine dans l’eau.

Les lumières des effets éclairent la scène : un éclair qui rétrécit et
pâlit pour les impacts et explosions (`lightradius`, `lightradiusfade`,
`lightcolor`, comme `CL_AllocLightFlash`), une lumière qui suit la
roquette en vol (`TR_ROCKET`, `lighttime 0`). Leur éclairage suit la
passe de lumière de DarkPlacesRM : couleur × orientation de la surface ×
atténuation de `R_Shadow_MakeTextures` (`r_shadow_lightattenuationlinearscale
2`, `dividebias 1`). Au plus 32 lumières à la fois. Pas encore repris :
les ombres de ces lumières (elles traversent les murs), le reflet
spéculaire, les halos (`lightcorona`), le découpage des marques aux
bords des murs, les marques sur les portes et ascenseurs et
`surfaceparm nomarks`.

Touché, un joueur posé sur un point d’apparition joue `pain1` ou `pain2`
pendant 0,5 s (`pain_finished`) ; tué, `die1` ou `die2` au hasard, et sa
boîte descend à 5 unités de haut pour qu’on puisse marcher sur le corps.
Il réapparaît après `g_respawn_delay` (2 s) à son point de départ. Les
tirs le poussent comme vous (`damageforcescale 2`) : il suit alors la
même physique que le joueur, sans commandes, jusqu’à s’arrêter. Une
chute le blesse comme vous, et peut le tuer.

À la réapparition, son corps reste au sol (`player_body_detach`) : il
retombe en `MOVETYPE_TOSS` (immobile une fois posé, sauf poussé vers le
haut), reste solide, et disparaît 15 s après la mort
(`g_player_corpse_fade_time`) avec l’effet `morphed_damage_dissolve`. Un
corps touché ignore 5 points de chaque coup (au moins 1 passe) et est
réduit en morceaux sous -75 points de vie
(`g_player_corpse_health_limit`) ; une chute le blesse dès 150 unités/s
de vitesse perdue, sans plafond. Pas encore repris : les morceaux
eux-mêmes (le corps disparaît), plus d’un corps à la fois par joueur
(un nouveau corps remplace le précédent), votre propre corps, et le choix
d’un autre point d’apparition.

Pas encore repris : les doubles sauts et sauts muraux et l’esquive
(désactivés par défaut, `g_walljump 0`, `g_dodging 0`), le contrôle aérien
CPMA, le feu de la lave, le bouclier d’apparition (`g_spawnshieldtime 0`),
les boutons et portes à tirer, les clés, `func_train`, `func_water`
(aucune carte ne l’utilise), les portes secrètes et les équipes des
déclencheurs.
`cargo test -p rexuiz-viewer -- --ignored` (données du jeu installées
nécessaires) fait marcher et sauter un joueur depuis chaque point
d’apparition de `accident`, essaie chaque téléporteur d’`accident` et chaque
jump pad de `silvercity`, fait nager un joueur dans `slimepit`, grimpe
aux échelles de `desertfactory`, `nr_piece-o-cake`, `ons-reborn` et
`turret_test`, vérifie que les `trigger_hurt` tuent, ramasse chaque objet
d’`accident`, `silvercity`, `dieselpower` et `toxic`, et vérifie
ascenseurs, portes, boutons et déclencheurs sur plusieurs cartes.

Limites : les modèles MD3 restent sur leur première image, les armes des
joueurs ne s’animent pas (pas de tir), et il n’y a ni
`rgbGen` ni `deformVertexes` (sauf `autosprite` des projectiles), ni ciel en couches de nuages,
ni ombres. Le culling combine la visibilité par
cluster et le champ de vision, pour les surfaces comme pour les modèles.
