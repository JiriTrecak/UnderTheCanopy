//! Line icons drawn with egui's painter: strokes on a 24-unit grid in the style of the
//! mockup's (Lucide-like) icons, so the editor needs no icon font or images.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Map,
    Units,
    Abilities,
    Effects,
    Buildings,
    Races,
    Assets,
    Exit,
    Undo,
    Redo,
    Plus,
    Close,
    ChevronRight,
    ChevronLeft,
    ChevronDown,
    Search,
    Robot,
    PanelLeft,
    File,
    Send,
    // The block editor's tools.
    Raise,
    Level,
    Paint,
    Ramp,
    Cut,
    Cells,
    Wall,
    Place,
    Round,
    Select,
    Shape,
    Slope,
    // The block editor's views.
    Blocks,
    World,
    Pathing,
    Split,
    // The map view's panels.
    Minimap,
    Symmetry,
    // The light layer: a lantern's glow.
    Light,
    // Campaigns: the rail's banner, the Tech view's tree.
    Campaign,
    Tech,
    // The combat lab: a flask.
    Lab,
    // Atmospheres (D124): a sun over the horizon.
    Atmosphere,
    // The ground brush (D125): soil in layers.
    Ground,
    // The grass brush (D127): a tuft of blades.
    Grass,
    // The Detail brush (D133): flat stones lying on the ground.
    Detail,
    // The Scatter brush (D164): three-leaved sprigs strewn about.
    Scatter,
    // The Patch tool (D169): a blob with big caps inside and small dots round its rim.
    Patch,
    // The Outline tool (D191): a smooth closed curve with three of its points.
    Outline,
    // The River tool (D191): a river winding between its banks, a point on it.
    River,
    // The Hill tool (D191): a mound seen from above, its contours nested.
    Hill,
    // Campaign outlines (D110): the early access line, the tabletop's eraser and springs.
    Lock,
    Eraser,
    Wave,
    // The maps editor's header: an open folder (Load).
    Load,
    // The map editor's toolbar (D142): mountains, a tree, a crate, sliders, a bug, a
    // film camera.
    Terrain,
    Foliage,
    Doodads,
    Settings,
    Debug,
    Camera,
}

/// One stroke of an icon: an open or closed polyline in grid units.
enum Part {
    Open(Vec<[f32; 2]>),
    Closed(Vec<[f32; 2]>),
}

fn arc(center: [f32; 2], radius: [f32; 2], from: f32, to: f32) -> Vec<[f32; 2]> {
    let steps = (((to - from).abs() / (PI / 12.0)).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            [
                center[0] + radius[0] * a.cos(),
                center[1] + radius[1] * a.sin(),
            ]
        })
        .collect()
}

fn circle(center: [f32; 2], r: f32) -> Part {
    let mut points = arc(center, [r, r], 0.0, 2.0 * PI);
    points.pop();
    Part::Closed(points)
}

fn parts(icon: Icon) -> Vec<Part> {
    use Part::{Closed, Open};
    match icon {
        Icon::Logo => {
            let mut canopy = arc([12.0, 12.0], [8.5, 8.5], PI, 2.0 * PI);
            canopy.extend([
                [18.0, 11.2],
                [15.0, 11.3],
                [12.0, 12.0],
                [9.0, 11.3],
                [6.0, 11.2],
            ]);
            vec![Open(vec![[12.0, 21.0], [12.0, 12.0]]), Closed(canopy)]
        }
        Icon::Map => vec![
            Closed(vec![
                [9.0, 4.0],
                [3.0, 6.0],
                [3.0, 20.0],
                [9.0, 18.0],
                [15.0, 20.0],
                [21.0, 18.0],
                [21.0, 4.0],
                [15.0, 6.0],
            ]),
            Open(vec![[9.0, 4.0], [9.0, 18.0]]),
            Open(vec![[15.0, 6.0], [15.0, 20.0]]),
        ],
        Icon::Units => vec![
            circle([9.0, 8.0], 3.5),
            Open(arc([9.0, 20.0], [6.5, 5.5], PI, 2.0 * PI)),
            Open(arc([16.0, 8.0], [3.4, 3.4], -PI / 2.0, PI / 2.0)),
            Open(vec![[18.0, 14.8], [20.0, 16.0], [21.0, 17.8], [21.5, 20.0]]),
        ],
        Icon::Abilities => vec![
            Closed(vec![
                [12.0, 3.0],
                [13.8, 8.2],
                [19.0, 10.0],
                [13.8, 11.8],
                [12.0, 17.0],
                [10.2, 11.8],
                [5.0, 10.0],
                [10.2, 8.2],
            ]),
            Closed(vec![
                [19.0, 15.0],
                [19.7, 17.3],
                [22.0, 18.0],
                [19.7, 18.7],
                [19.0, 21.0],
                [18.3, 18.7],
                [16.0, 18.0],
                [18.3, 17.3],
            ]),
        ],
        Icon::Effects => vec![Closed(vec![
            [12.0, 3.0],
            [13.6, 6.2],
            [16.0, 9.2],
            [17.0, 13.0],
            [16.3, 15.6],
            [14.6, 17.4],
            [12.0, 18.2],
            [9.4, 17.4],
            [7.7, 15.6],
            [7.0, 13.0],
            [7.7, 10.4],
            [9.2, 8.4],
            [10.2, 10.6],
            [11.4, 11.4],
            [11.0, 7.6],
        ])],
        Icon::Buildings => vec![
            Open(vec![[3.0, 10.5], [12.0, 4.0], [21.0, 10.5]]),
            Open(vec![[5.0, 9.0], [5.0, 20.0], [19.0, 20.0], [19.0, 9.0]]),
            Open(vec![[10.0, 20.0], [10.0, 15.0], [14.0, 15.0], [14.0, 20.0]]),
        ],
        Icon::Races => vec![
            Open(vec![[5.0, 21.0], [5.0, 4.0]]),
            Open(vec![
                [5.0, 4.0],
                [17.0, 4.0],
                [14.5, 8.0],
                [17.0, 12.0],
                [5.0, 12.0],
            ]),
        ],
        Icon::Assets => vec![
            Closed(vec![
                [12.0, 3.0],
                [20.0, 7.5],
                [20.0, 16.5],
                [12.0, 21.0],
                [4.0, 16.5],
                [4.0, 7.5],
            ]),
            Open(vec![[4.0, 7.5], [12.0, 12.0], [20.0, 7.5]]),
            Open(vec![[12.0, 12.0], [12.0, 21.0]]),
        ],
        Icon::Exit => vec![
            Open(vec![[9.0, 21.0], [5.0, 21.0], [5.0, 3.0], [9.0, 3.0]]),
            Open(vec![[16.0, 17.0], [21.0, 12.0], [16.0, 7.0]]),
            Open(vec![[21.0, 12.0], [9.0, 12.0]]),
        ],
        Icon::Undo | Icon::Redo => {
            let mut tail = vec![[4.0, 9.0], [14.0, 9.0]];
            tail.extend(arc([14.0, 15.0], [6.0, 6.0], -PI / 2.0, PI / 2.0));
            tail.push([11.0, 21.0]);
            let mut parts = vec![Open(vec![[9.0, 14.0], [4.0, 9.0], [9.0, 4.0]]), Open(tail)];
            if icon == Icon::Redo {
                for part in &mut parts {
                    let (Open(points) | Closed(points)) = part;
                    for p in points {
                        p[0] = 24.0 - p[0];
                    }
                }
            }
            parts
        }
        Icon::Plus => vec![
            Open(vec![[12.0, 5.0], [12.0, 19.0]]),
            Open(vec![[5.0, 12.0], [19.0, 12.0]]),
        ],
        Icon::Close => vec![
            Open(vec![[6.0, 6.0], [18.0, 18.0]]),
            Open(vec![[18.0, 6.0], [6.0, 18.0]]),
        ],
        Icon::ChevronRight => vec![Open(vec![[9.0, 6.0], [15.0, 12.0], [9.0, 18.0]])],
        Icon::ChevronLeft => vec![Open(vec![[15.0, 6.0], [9.0, 12.0], [15.0, 18.0]])],
        Icon::ChevronDown => vec![Open(vec![[6.0, 9.0], [12.0, 15.0], [18.0, 9.0]])],
        Icon::Search => vec![
            circle([11.0, 11.0], 7.0),
            Open(vec![[20.0, 20.0], [16.5, 16.5]]),
        ],
        // A robot's head: the assistant.
        Icon::Robot => vec![
            Closed(vec![[4.0, 8.0], [20.0, 8.0], [20.0, 20.0], [4.0, 20.0]]),
            Open(vec![[12.0, 8.0], [12.0, 4.5]]),
            circle([12.0, 3.5], 1.2),
            Open(vec![[2.0, 12.5], [2.0, 15.5]]),
            Open(vec![[22.0, 12.5], [22.0, 15.5]]),
            circle([8.5, 13.0], 1.4),
            circle([15.5, 13.0], 1.4),
            Open(vec![[9.0, 17.0], [15.0, 17.0]]),
        ],
        // A window with its left column: the library.
        Icon::PanelLeft => vec![
            Closed(vec![[3.0, 4.0], [21.0, 4.0], [21.0, 20.0], [3.0, 20.0]]),
            Open(vec![[9.0, 4.0], [9.0, 20.0]]),
        ],
        Icon::File => vec![
            Closed(vec![
                [14.0, 3.0],
                [6.0, 3.0],
                [6.0, 21.0],
                [18.0, 21.0],
                [18.0, 7.0],
            ]),
            Open(vec![[14.0, 3.0], [14.0, 7.0], [18.0, 7.0]]),
        ],
        Icon::Send => vec![
            Open(vec![[12.0, 19.0], [12.0, 5.0]]),
            Open(vec![[6.0, 11.0], [12.0, 5.0], [18.0, 11.0]]),
        ],
        // A block with an arrow up out of it.
        Icon::Raise => vec![
            Closed(vec![[5.0, 14.0], [19.0, 14.0], [19.0, 20.0], [5.0, 20.0]]),
            Open(vec![[12.0, 11.0], [12.0, 3.0]]),
            Open(vec![[8.5, 6.5], [12.0, 3.0], [15.5, 6.5]]),
        ],
        // Two blocks of different heights brought to one line.
        Icon::Level => vec![
            Open(vec![[3.0, 9.0], [21.0, 9.0]]),
            Closed(vec![[4.0, 12.0], [11.0, 12.0], [11.0, 20.0], [4.0, 20.0]]),
            Closed(vec![[13.0, 15.0], [20.0, 15.0], [20.0, 20.0], [13.0, 20.0]]),
            Open(vec![[16.5, 12.5], [16.5, 10.5]]),
        ],
        // A brush.
        Icon::Paint => vec![
            Open(vec![[20.0, 4.0], [11.0, 13.0]]),
            Closed(vec![
                [11.0, 13.0],
                [8.0, 13.5],
                [6.0, 16.0],
                [4.0, 20.5],
                [8.5, 18.5],
                [10.5, 16.5],
                [11.5, 14.5],
            ]),
        ],
        // A slope down from a level.
        Icon::Ramp => vec![Closed(vec![
            [3.0, 20.0],
            [3.0, 7.0],
            [9.0, 7.0],
            [16.0, 17.0],
            [21.0, 17.0],
            [21.0, 20.0],
        ])],
        // A block with its corner cut off.
        Icon::Cut => vec![
            Closed(vec![
                [4.0, 4.0],
                [20.0, 4.0],
                [20.0, 12.0],
                [12.0, 20.0],
                [4.0, 20.0],
            ]),
            Open(vec![[16.0, 21.0], [21.0, 16.0]]),
        ],
        // A grid of cells.
        Icon::Cells => vec![
            Closed(vec![[4.0, 4.0], [20.0, 4.0], [20.0, 20.0], [4.0, 20.0]]),
            Open(vec![[9.33, 4.0], [9.33, 20.0]]),
            Open(vec![[14.67, 4.0], [14.67, 20.0]]),
            Open(vec![[4.0, 9.33], [20.0, 9.33]]),
            Open(vec![[4.0, 14.67], [20.0, 14.67]]),
        ],
        // A wall of stones.
        Icon::Wall => vec![
            Closed(vec![[3.0, 5.0], [21.0, 5.0], [21.0, 19.0], [3.0, 19.0]]),
            Open(vec![[3.0, 9.67], [21.0, 9.67]]),
            Open(vec![[3.0, 14.33], [21.0, 14.33]]),
            Open(vec![[9.0, 5.0], [9.0, 9.67]]),
            Open(vec![[15.0, 5.0], [15.0, 9.67]]),
            Open(vec![[12.0, 9.67], [12.0, 14.33]]),
            Open(vec![[9.0, 14.33], [9.0, 19.0]]),
            Open(vec![[15.0, 14.33], [15.0, 19.0]]),
        ],
        // A map pin.
        // Something set down on the ground: an arrow onto a spot.
        Icon::Place => {
            let mut ground = arc([12.0, 18.0], [8.5, 3.2], 0.0, 2.0 * PI);
            ground.pop();
            vec![
                Closed(ground),
                Open(vec![[12.0, 2.5], [12.0, 14.0]]),
                Open(vec![[7.5, 9.5], [12.0, 14.0], [16.5, 9.5]]),
            ]
        }
        // A block's corner rounded off.
        Icon::Round => {
            let mut edge = vec![[4.0, 20.0], [4.0, 13.0]];
            edge.extend(arc([13.0, 13.0], [9.0, 9.0], PI, 1.5 * PI));
            edge.push([20.0, 4.0]);
            vec![Open(edge)]
        }
        // Rolling ground: a hill and a hollow over a level.
        Icon::Shape => vec![
            Open(vec![
                [2.5, 17.0],
                [5.0, 15.5],
                [7.5, 12.0],
                [10.0, 9.5],
                [12.5, 10.0],
                [14.5, 13.0],
                [16.5, 15.5],
                [19.0, 15.0],
                [21.5, 13.0],
            ]),
            Open(vec![[2.5, 20.5], [21.5, 20.5]]),
        ],
        // A hill rising smoothly from low ground to a plateau.
        Icon::Slope => vec![Closed(vec![
            [3.0, 20.0],
            [3.0, 17.0],
            [6.0, 16.8],
            [9.0, 15.5],
            [12.0, 12.0],
            [15.0, 8.5],
            [18.0, 7.2],
            [21.0, 7.0],
            [21.0, 20.0],
        ])],
        // An arrow cursor.
        Icon::Select => vec![Closed(vec![
            [5.0, 3.0],
            [5.0, 19.0],
            [9.5, 15.0],
            [12.5, 21.5],
            [15.0, 20.4],
            [12.0, 14.0],
            [18.0, 14.0],
        ])],
        // A block, seen from above a corner.
        Icon::Blocks => vec![
            Closed(vec![
                [12.0, 3.0],
                [20.0, 7.5],
                [20.0, 16.5],
                [12.0, 21.0],
                [4.0, 16.5],
                [4.0, 7.5],
            ]),
            Open(vec![[4.0, 7.5], [12.0, 12.0], [20.0, 7.5]]),
            Open(vec![[12.0, 12.0], [12.0, 21.0]]),
        ],
        // Hills under a sun: the world made of the blocks.
        Icon::World => vec![
            Open(vec![
                [2.5, 19.0],
                [9.0, 9.5],
                [13.0, 15.0],
                [16.0, 11.5],
                [21.5, 19.0],
            ]),
            Open(vec![[2.5, 19.0], [21.5, 19.0]]),
            circle([17.0, 5.5], 2.2),
        ],
        // A winding route between two stops: where units walk.
        Icon::Pathing => vec![
            Open(vec![[6.0, 17.5], [6.0, 12.0], [18.0, 12.0], [18.0, 6.5]]),
            circle([6.0, 19.5], 2.0),
            circle([18.0, 4.5], 2.0),
        ],
        // Two views side by side.
        Icon::Split => vec![
            Closed(vec![[2.5, 5.0], [11.0, 5.0], [11.0, 19.0], [2.5, 19.0]]),
            Closed(vec![[13.0, 5.0], [21.5, 5.0], [21.5, 19.0], [13.0, 19.0]]),
        ],
        // A map's square with the camera's view in it.
        Icon::Minimap => vec![
            Closed(vec![[3.0, 3.0], [21.0, 3.0], [21.0, 21.0], [3.0, 21.0]]),
            Closed(vec![[7.0, 11.0], [15.0, 11.0], [17.0, 17.0], [5.0, 17.0]]),
            circle([16.0, 7.0], 1.5),
        ],
        // Two halves mirrored across a dashed line.
        Icon::Symmetry => vec![
            Closed(vec![[3.0, 7.0], [9.5, 7.0], [9.5, 17.0], [3.0, 17.0]]),
            Closed(vec![[14.5, 7.0], [21.0, 7.0], [21.0, 17.0], [14.5, 17.0]]),
            Open(vec![[12.0, 3.0], [12.0, 6.0]]),
            Open(vec![[12.0, 10.5], [12.0, 13.5]]),
            Open(vec![[12.0, 18.0], [12.0, 21.0]]),
        ],
        // A light with its rays, over the pool it casts.
        Icon::Light => vec![
            circle([12.0, 9.0], 3.5),
            Open(vec![[12.0, 2.0], [12.0, 3.5]]),
            Open(vec![[5.0, 9.0], [6.5, 9.0]]),
            Open(vec![[17.5, 9.0], [19.0, 9.0]]),
            Open(vec![[7.0, 4.0], [8.1, 5.1]]),
            Open(vec![[17.0, 4.0], [15.9, 5.1]]),
            Open(arc([12.0, 18.5], [8.5, 2.5], 0.0, 2.0 * PI)),
        ],
        // A banner on its pole: a campaign.
        Icon::Campaign => vec![
            Open(vec![[5.0, 21.0], [5.0, 3.0]]),
            Closed(vec![
                [5.0, 4.0],
                [19.0, 4.0],
                [16.0, 8.5],
                [19.0, 13.0],
                [5.0, 13.0],
            ]),
        ],
        Icon::Lock => vec![
            Closed(vec![[5.0, 11.0], [19.0, 11.0], [19.0, 21.0], [5.0, 21.0]]),
            Open({
                let mut p = vec![[8.0, 11.0]];
                p.extend(arc([12.0, 7.0], [4.0, 4.0], PI, 2.0 * PI));
                p.push([16.0, 11.0]);
                p
            }),
        ],
        Icon::Eraser => vec![
            Closed(vec![
                [4.0, 15.0],
                [13.0, 6.0],
                [19.0, 12.0],
                [12.0, 19.0],
                [8.0, 19.0],
            ]),
            Open(vec![[8.0, 19.0], [20.0, 19.0]]),
        ],
        Icon::Wave => vec![
            Open(vec![
                [3.0, 9.0],
                [6.0, 7.5],
                [9.0, 9.0],
                [12.0, 10.5],
                [15.0, 9.0],
                [18.0, 7.5],
                [21.0, 9.0],
            ]),
            Open(vec![
                [3.0, 15.0],
                [6.0, 13.5],
                [9.0, 15.0],
                [12.0, 16.5],
                [15.0, 15.0],
                [18.0, 13.5],
                [21.0, 15.0],
            ]),
        ],
        // A flask: the combat lab.
        Icon::Atmosphere => {
            let mut parts = vec![
                Open(arc([12.0, 16.0], [5.0, 5.0], PI, 2.0 * PI)),
                Open(vec![[3.0, 16.0], [21.0, 16.0]]),
                Open(vec![[7.0, 20.0], [17.0, 20.0]]),
            ];
            for a in [PI * 1.1, PI * 1.3, PI * 1.5, PI * 1.7, PI * 1.9] {
                let (c, s) = (a.cos(), a.sin());
                parts.push(Open(vec![
                    [12.0 + c * 7.0, 16.0 + s * 7.0],
                    [12.0 + c * 9.0, 16.0 + s * 9.0],
                ]));
            }
            parts
        }
        Icon::Ground => vec![
            Open(vec![
                [3.0, 9.0],
                [7.0, 7.5],
                [12.0, 9.0],
                [17.0, 7.5],
                [21.0, 9.0],
            ]),
            Open(vec![
                [3.0, 14.0],
                [7.0, 12.5],
                [12.0, 14.0],
                [17.0, 12.5],
                [21.0, 14.0],
            ]),
            Open(vec![
                [3.0, 19.0],
                [7.0, 17.5],
                [12.0, 19.0],
                [17.0, 17.5],
                [21.0, 19.0],
            ]),
        ],
        // A flat stone, a smaller one and a pebble.
        Icon::Detail => vec![
            Closed(vec![
                [3.0, 13.5],
                [4.5, 9.5],
                [8.5, 7.5],
                [12.5, 8.5],
                [14.0, 12.0],
                [12.0, 15.5],
                [6.5, 16.0],
            ]),
            Closed(vec![
                [15.5, 7.0],
                [17.5, 4.5],
                [20.5, 5.0],
                [21.5, 7.5],
                [19.5, 9.5],
                [16.5, 9.0],
            ]),
            Closed(vec![
                [14.5, 17.0],
                [16.5, 15.5],
                [19.0, 16.5],
                [19.0, 19.0],
                [16.0, 19.5],
            ]),
        ],
        // Five blades from one root, curving outward.
        Icon::Scatter => vec![
            circle([7.0, 7.0], 2.5),
            circle([11.0, 9.5], 2.5),
            circle([6.5, 11.5], 2.5),
            circle([17.0, 14.0], 2.0),
            circle([14.5, 18.0], 2.0),
            circle([19.0, 18.5], 2.0),
            circle([5.0, 19.5], 1.2),
            circle([19.5, 5.5], 1.2),
        ],
        Icon::Outline => {
            let mut curve = arc([12.0, 12.5], [8.5, 7.0], 0.0, 2.0 * PI);
            curve.pop();
            vec![
                Part::Closed(curve),
                circle([20.5, 12.5], 1.6),
                circle([7.75, 6.4], 1.6),
                circle([7.75, 18.6], 1.6),
            ]
        }
        Icon::River => vec![
            Open(vec![
                [3.0, 4.0],
                [7.0, 7.5],
                [8.0, 11.5],
                [12.0, 14.0],
                [16.5, 15.0],
                [19.0, 20.0],
            ]),
            Open(vec![
                [8.0, 3.0],
                [11.5, 6.0],
                [12.5, 9.5],
                [15.5, 11.0],
                [20.0, 12.0],
                [21.5, 15.0],
            ]),
            circle([12.0, 10.5], 1.5),
        ],
        Icon::Hill => {
            let mut outer = arc([12.0, 12.5], [9.0, 7.5], 0.0, 2.0 * PI);
            outer.pop();
            let mut inner = arc([12.5, 12.0], [5.0, 4.0], 0.0, 2.0 * PI);
            inner.pop();
            vec![Closed(outer), Closed(inner), circle([13.0, 11.5], 1.0)]
        }
        Icon::Patch => vec![
            Closed(vec![
                [5.0, 9.0],
                [9.0, 4.5],
                [15.0, 4.0],
                [20.0, 8.0],
                [20.5, 14.5],
                [17.0, 19.5],
                [10.0, 20.5],
                [4.5, 16.5],
            ]),
            circle([10.5, 11.0], 2.6),
            circle([15.0, 13.5], 2.0),
            circle([10.0, 16.0], 1.2),
            circle([7.0, 7.0], 0.6),
            circle([17.5, 7.0], 0.6),
            circle([18.5, 17.0], 0.6),
        ],
        Icon::Grass => vec![
            Open(vec![[3.0, 20.0], [21.0, 20.0]]),
            Open(vec![[12.0, 20.0], [11.5, 12.0], [12.0, 3.0]]),
            Open(vec![[10.5, 20.0], [8.5, 13.0], [5.0, 7.0]]),
            Open(vec![[13.5, 20.0], [15.5, 13.0], [19.0, 7.0]]),
            Open(vec![[9.0, 20.0], [6.0, 16.0], [2.5, 13.5]]),
            Open(vec![[15.0, 20.0], [18.0, 16.0], [21.5, 13.5]]),
        ],
        Icon::Lab => vec![
            Open(vec![[9.0, 3.0], [15.0, 3.0]]),
            Closed(vec![
                [10.0, 3.0],
                [10.0, 9.0],
                [4.5, 19.0],
                [5.5, 21.0],
                [18.5, 21.0],
                [19.5, 19.0],
                [14.0, 9.0],
                [14.0, 3.0],
            ]),
            Open(vec![[7.0, 15.0], [17.0, 15.0]]),
        ],
        // A hall over three branches: a tech tree.
        Icon::Load => vec![
            Closed(vec![
                [3.0, 19.0],
                [3.0, 5.0],
                [9.0, 5.0],
                [11.0, 7.5],
                [18.0, 7.5],
                [18.0, 10.5],
            ]),
            Closed(vec![[3.0, 19.0], [6.5, 10.5], [21.5, 10.5], [18.0, 19.0]]),
        ],
        Icon::Terrain => vec![
            Open(vec![[2.5, 19.5], [21.5, 19.5]]),
            Open(vec![
                [3.0, 19.5],
                [9.5, 7.0],
                [14.0, 15.0],
                [16.0, 11.5],
                [21.0, 19.5],
            ]),
            Open(vec![[7.6, 10.6], [9.5, 12.0], [11.4, 10.6]]),
        ],
        Icon::Foliage => {
            let mut crown = arc([12.0, 9.5], [6.5, 6.5], 0.0, 2.0 * PI);
            crown.pop();
            vec![
                Closed(crown),
                Open(vec![[12.0, 21.0], [12.0, 12.0]]),
                Open(vec![[12.0, 15.0], [15.0, 12.5]]),
                Open(vec![[8.0, 21.0], [16.0, 21.0]]),
            ]
        }
        Icon::Doodads => vec![
            Closed(vec![[4.0, 8.0], [20.0, 8.0], [20.0, 20.0], [4.0, 20.0]]),
            Open(vec![[4.0, 8.0], [7.0, 4.0], [17.0, 4.0], [20.0, 8.0]]),
            Open(vec![[4.0, 8.0], [20.0, 20.0]]),
            Open(vec![[20.0, 8.0], [4.0, 20.0]]),
        ],
        Icon::Settings => vec![
            Open(vec![[4.0, 6.0], [20.0, 6.0]]),
            Open(vec![[4.0, 12.0], [20.0, 12.0]]),
            Open(vec![[4.0, 18.0], [20.0, 18.0]]),
            circle([9.0, 6.0], 2.0),
            circle([15.5, 12.0], 2.0),
            circle([7.5, 18.0], 2.0),
        ],
        Icon::Debug => {
            let mut body = arc([12.0, 14.0], [4.5, 6.0], 0.0, 2.0 * PI);
            body.pop();
            vec![
                Closed(body),
                Open(arc([12.0, 8.0], [2.6, 2.6], PI, 2.0 * PI)),
                Open(vec![[12.0, 9.0], [12.0, 20.0]]),
                Open(vec![[7.5, 11.0], [3.5, 9.0]]),
                Open(vec![[16.5, 11.0], [20.5, 9.0]]),
                Open(vec![[7.5, 14.5], [3.0, 14.5]]),
                Open(vec![[16.5, 14.5], [21.0, 14.5]]),
                Open(vec![[8.0, 18.0], [4.0, 20.5]]),
                Open(vec![[16.0, 18.0], [20.0, 20.5]]),
            ]
        }
        Icon::Camera => vec![
            Closed(vec![[3.0, 8.0], [15.0, 8.0], [15.0, 17.0], [3.0, 17.0]]),
            Closed(vec![[15.0, 11.0], [21.0, 8.0], [21.0, 17.0], [15.0, 14.0]]),
            circle([6.5, 5.0], 2.0),
            circle([11.5, 5.0], 2.0),
        ],
        Icon::Tech => vec![
            Closed(vec![[9.0, 3.0], [15.0, 3.0], [15.0, 8.0], [9.0, 8.0]]),
            Open(vec![[12.0, 8.0], [12.0, 12.0]]),
            Open(vec![[5.0, 15.0], [5.0, 12.0], [19.0, 12.0], [19.0, 15.0]]),
            Open(vec![[12.0, 12.0], [12.0, 15.0]]),
            circle([5.0, 18.0], 2.5),
            circle([12.0, 18.0], 2.5),
            circle([19.0, 18.0], 2.5),
        ],
    }
}

/// Draws `icon` filling `rect` (square) in `color`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - egui::vec2(12.0, 12.0) * scale;
    let stroke = Stroke::new((1.75 * scale).max(1.0), color);
    let map = |points: Vec<[f32; 2]>| -> Vec<Pos2> {
        points
            .into_iter()
            .map(|[x, y]| origin + egui::vec2(x, y) * scale)
            .collect()
    };
    for part in parts(icon) {
        painter.add(match part {
            Part::Open(points) => Shape::line(map(points), stroke),
            Part::Closed(points) => Shape::closed_line(map(points), stroke),
        });
    }
}

/// A square of `size` centred on `center`.
pub fn square(center: Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, egui::vec2(size, size))
}
