# Visionneuse de cartes Rexuiz

`cargo run --release -p rexuiz-viewer -- [CARTE] [--data RÉPERTOIRE]... [--no-vsync] [--no-culling] [--camera X Y Z LACET TANGAGE]`

Sans `--data`, la visionneuse monte `~/Rexuiz/data` puis `~/.rexuiz/data`.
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
désactive le culling par visibilité.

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
telle quelle). Les `func_wall` bloquent comme le monde. Pas encore repris :
les échelles, les doubles sauts et sauts muraux, l’esquive, le contrôle
aérien CPMA, les portes et plateformes mobiles (traversables pour l’instant),
les dégâts de la lave et du slime, les équipes des déclencheurs.
`cargo test -p rexuiz-viewer -- --ignored` (données du jeu installées
nécessaires) fait marcher et sauter un joueur depuis chaque point
d’apparition de `accident`, essaie chaque téléporteur d’`accident` et chaque
jump pad de `silvercity`, et fait nager un joueur dans `slimepit`.

Limites : les modèles restent sur leur première image, et il n’y
a ni ZYM/DPM, ni `rgbGen`/`deformVertexes`, ni ciel en couches de nuages,
ni ombres ou lumières dynamiques. Le culling combine la visibilité par
cluster et le champ de vision, pour les surfaces comme pour les modèles.
