use super::{Drawing, PartData, PartItem, accent, count, display};
use crate::{model::{TextAlign, VerticalAlign}, Error, Result};
use std::f64::consts::PI;

pub(super) mod centered;

pub(super) fn render(drawing: &mut Drawing, category: &str, variant: usize, data: &PartData, theme: &crate::design::Theme) -> Result<()> {
    if let Some(drawn) = centered::render(drawing, category, variant, data, theme) { return drawn; }
    match category {
        "tree" => tree(drawing,variant,data),
        "correlation" => network(drawing,variant,data),
        "gantt-chart" => timeline(drawing,data),
        "map" => map(drawing,variant,data),
        _ => {
            let PartData::Items { items, center } = data else { return Err(Error::Invalid("this diagram requires labeled items".into())); };
            match category {
                "cross" => formula(drawing,items,center),
                "scale-contrast" | "grow" | "ranking" => quantities(drawing,items,category,variant),
                "list" | "list-horizontal" | "list-enumeration" => list(drawing,items,category,variant),
                _ => Err(Error::Unsupported("unknown diagram recipe".into())),
            }
        }
    }
}

/// Numbers, names and explanations beside each other, with a thin line below each entry.
fn list(drawing: &mut Drawing, items: &[PartItem], category: &str, variant: usize) -> Result<()> {
    if variant == 3 { return open_list(drawing, items, category); }
    let cell_height=400.0/items.len() as f64;
    for (index,item) in items.iter().enumerate() {
        let top=88.0+index as f64*cell_height;
        drawing.text_on(&format!("{:02}",index+1),[24.0,top+10.0,56.0,40.0],24.0,&accent(index),"@lt1",true,TextAlign::Left);
        drawing.text(&item.label,[104.0,top+8.0,360.0,42.0],20.0,"@dk1",true,TextAlign::Left);
        drawing.text(&item.detail,[490.0,top+8.0,622.0,cell_height-18.0],16.0,"@dk2",false,TextAlign::Left);
        drawing.rect([24.0,top+cell_height-12.0,1088.0,1.0],"@lt2");
    }
    Ok(())
}

fn open_list(drawing: &mut Drawing, items: &[PartItem], category: &str) -> Result<()> {
    count(items.len(), 2, if category == "list-horizontal" { 4 } else { 8 })?;
    let columns = if category == "list" { 1 } else if category == "list-horizontal" { items.len() } else if items.len() <= 4 { 2 } else { 3 };
    let rows = items.len().div_ceil(columns);
    let gap = if category == "list" { 16.0 } else { 32.0 };
    let cell_width = (1104.0 - 48.0 * (columns - 1) as f64) / columns as f64;
    let cell_height = (400.0 - gap * (rows - 1) as f64) / rows as f64;
    for (index, item) in items.iter().enumerate() {
        let left = 24.0 + (index % columns) as f64 * (cell_width + 48.0);
        let top = 88.0 + (index / columns) as f64 * (cell_height + gap);
        if category == "list" {
            drawing.text(&item.label, [left, top, 320.0, cell_height], 22.0, "@dk1", true, TextAlign::Left);
            drawing.text(&item.detail, [left + 368.0, top, cell_width - 368.0, cell_height], 18.0, "@dk2", false, TextAlign::Left);
        } else {
            let heading_height = if category == "list-horizontal" { 112.0 } else { cell_height.min(144.0) / 3.0 };
            let detail_top = top + heading_height + 16.0;
            drawing.text(&item.label, [left, top, cell_width, heading_height], if category == "list-horizontal" { 26.0 } else { 22.0 }, "@dk1", true, TextAlign::Left);
            drawing.text(&item.detail, [left, detail_top, cell_width, cell_height - heading_height - 16.0], 18.0, "@dk2", false, TextAlign::Left);
        }
    }
    Ok(())
}

fn filled_arrow(drawing: &mut Drawing, start: [f64;2], end: [f64;2], width: f64, color: &str) {
    let distance=((end[0]-start[0]).powi(2)+(end[1]-start[1]).powi(2)).sqrt();
    if distance<1.0 { return; }
    let unit=[(end[0]-start[0])/distance,(end[1]-start[1])/distance]; let normal=[-unit[1],unit[0]];
    let shoulder=[end[0]-unit[0]*(width*0.8).min(distance*0.6),end[1]-unit[1]*(width*0.8).min(distance*0.6)];
    let offset=|point:[f64;2],amount:f64| [point[0]+normal[0]*amount,point[1]+normal[1]*amount];
    drawing.polygon(vec![offset(start,width*0.22),offset(shoulder,width*0.22),offset(shoulder,width*0.5),end,offset(shoulder,-width*0.5),offset(shoulder,-width*0.22),offset(start,-width*0.22)],color,color);
}

fn node_positions(length: usize, center: [f64;2], radius: [f64;2]) -> Vec<[f64;2]> {
    (0..length).map(|index| { let angle=-PI/2.0+2.0*PI*index as f64/length as f64; [center[0]+radius[0]*angle.cos(),center[1]+radius[1]*angle.sin()] }).collect()
}

fn tree(drawing: &mut Drawing, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Tree { nodes }=data else {return Err(Error::Invalid("tree data required".into()));};
    let mut children=vec![Vec::new();nodes.len()]; let mut root=0;
    for (index,node) in nodes.iter().enumerate() { if let Some(parent)=&node.parent { children[nodes.iter().position(|entry|&entry.id==parent).expect("validated tree")].push(index); } else { root=index; } }
    fn leaves(index:usize,children:&[Vec<usize>])->usize { if children[index].is_empty() {1} else {children[index].iter().map(|child|leaves(*child,children)).sum()} }
    fn arrange(index:usize,depth:usize,start:f64,span:f64,children:&[Vec<usize>],positions:&mut [[f64;3]],order:&mut Vec<usize>) {
        positions[index]=[depth as f64,start+span/2.0,span]; order.push(index);
        let total=leaves(index,children) as f64; let mut cursor=start;
        for child in &children[index] { let width=span*leaves(*child,children) as f64/total; arrange(*child,depth+1,cursor,width,children,positions,order);cursor+=width; }
    }
    let mut positions=vec![[0.0;3];nodes.len()]; let mut order=Vec::new();
    arrange(root,0,0.0,1.0,&children,&mut positions,&mut order);
    let levels=positions.iter().map(|position|position[0] as usize).max().unwrap_or(0)+1;
    let mut boxes=vec![[0.0;4];nodes.len()];
    for (row,index) in order.iter().enumerate() {
        let [depth,center,span]=positions[*index];
        boxes[*index]=if variant==2 {let left=32.0+depth*56.0;[left,100.0+row as f64*392.0/nodes.len() as f64,1096.0-left,392.0/nodes.len() as f64-6.0]}
        else if variant==1 {let height=(span*392.0-14.0).min(88.0);if height<36.0 {return Err(Error::Limit("tree has too many sibling branches; use the outline variant or split the tree".into()));}[32.0+depth*1096.0/levels as f64,100.0+center*392.0-height/2.0,(1096.0/levels as f64-44.0).min(232.0),height]}
        else {let width=(span*1096.0-16.0).min(232.0);[32.0+center*1096.0-width/2.0,100.0+depth*392.0/levels as f64,width,(392.0/levels as f64-32.0).min(76.0)]};
    }
    for (parent,descendants) in children.iter().enumerate() { for child in descendants {
        let [left,top,width,height]=boxes[parent]; let [child_left,child_top,child_width,child_height]=boxes[*child];
        if variant==0 {let middle=(top+height+child_top)/2.0;drawing.line([left+width/2.0,top+height],[left+width/2.0,middle],false,"@accent1");drawing.line([left+width/2.0,middle],[child_left+child_width/2.0,middle],false,"@accent1");drawing.line([child_left+child_width/2.0,middle],[child_left+child_width/2.0,child_top],false,"@accent1");}
        else if variant==1 {let middle=(left+width+child_left)/2.0;drawing.line([left+width,top+height/2.0],[middle,top+height/2.0],false,"@accent1");drawing.line([middle,top+height/2.0],[middle,child_top+child_height/2.0],false,"@accent1");drawing.line([middle,child_top+child_height/2.0],[child_left,child_top+child_height/2.0],false,"@accent1");}
        else {drawing.line([child_left-16.0,top+height],[child_left-16.0,child_top+child_height/2.0],false,"@accent1");drawing.line([child_left-16.0,child_top+child_height/2.0],[child_left,child_top+child_height/2.0],false,"@accent1");}
    } }
    for (index,node) in nodes.iter().enumerate() {let [left,top,width,height]=boxes[index];let primary=index==root;
        drawing.rect(boxes[index],if primary {"@accent1"} else {"@lt2"});
        let (inset, size) = if variant==2 {(1.0, 18.0)} else {(6.0, 20.0)};
        let ink = if primary {(size, "@lt1", "@accent1", true)} else {(size, "@dk1", "@lt2", true)};
        // Lines come from above into the middle of a box of the first variant, and from the side into those of the others.
        centered::words(drawing, &node.label, [left+12.0, top+inset, width-24.0, height-2.0*inset], ink, if variant==0 {TextAlign::Center} else {TextAlign::Left}, VerticalAlign::Middle);
    }
    Ok(())
}

fn network(drawing: &mut Drawing, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Network { nodes, edges }=data else {return Err(Error::Invalid("network data required".into()));};
    let positions=if variant==0 {node_positions(nodes.len(),[576.0,292.0],[376.0,140.0])} else {(0..nodes.len()).map(|index| if variant==1 {[if index%2==0 {260.0} else {884.0},148.0+(index/2) as f64*140.0]} else {[200.0+(index%3) as f64*376.0,156.0+(index/3) as f64*260.0]}).collect()};
    let mut occupied:Vec<_>=positions.iter().map(|position|[position[0]-106.0,position[1]-48.0,212.0,138.0]).collect();
    let mut labels=Vec::new();
    for edge in edges {
        let from=positions[edge.from];let to=positions[edge.to];drawing.line(from,to,false,"@dk2");
        if edge.label.is_empty() {labels.push(None);continue;}
        let bounds=(0..=30).map(|index|0.5+if index%2==0 {index as f64*0.01} else {-(index as f64+1.0)*0.01}).map(|fraction|[from[0]+(to[0]-from[0])*fraction-64.0,from[1]+(to[1]-from[1])*fraction-13.0,128.0,28.0]).find(|candidate| {
            !occupied.iter().any(|other|candidate[0]<other[0]+other[2]+4.0 && other[0]<candidate[0]+candidate[2]+4.0 && candidate[1]<other[1]+other[3]+4.0 && other[1]<candidate[1]+candidate[3]+4.0)
        }).ok_or_else(||Error::Limit("relationship labels need more space; use fewer links or another variant".into()))?;
        occupied.push(bounds);labels.push(Some(bounds));
    }
    for (index,(edge,bounds)) in edges.iter().zip(labels).enumerate() {if let Some([left,top,width,height])=bounds {drawing.rect([left,top,width,height],"@lt1");drawing.text_on(&edge.label,[left+2.0,top+2.0,width-4.0,height-4.0],13.0,&accent(index),"@lt1",false,TextAlign::Center);}}
    for (index,(node,position)) in nodes.iter().zip(&positions).enumerate() { drawing.shape(if variant==0 {"ellipse"} else {"roundRect"},[position[0]-100.0,position[1]-44.0,200.0,88.0],"@lt1",&accent(index));
        centered::words(drawing,&node.label,[position[0]-80.0,position[1]-28.0,160.0,56.0],(20.0,"@dk1","@lt1",true),TextAlign::Center,VerticalAlign::Middle);
        if !node.detail.is_empty() {drawing.text(&node.detail,[position[0]-100.0,position[1]+48.0,200.0,40.0],14.0,"@dk2",false,TextAlign::Center);} }
    Ok(())
}

/// The rows of a matrix that is drawn as a native table, and the ID that the table gets, with a name for each of its cells.
pub(super) fn table(drawing: &mut Drawing, data: &PartData) -> Result<(String, Vec<Vec<String>>)> {
    let PartData::Matrix { rows,columns,cells,corner_label }=data else {return Err(Error::Invalid("matrix data required".into()));};
    let mut table=vec![std::iter::once(corner_label.clone()).chain(columns.iter().cloned()).collect::<Vec<_>>()];
    for (label,cells) in rows.iter().zip(cells) {table.push(std::iter::once(label.clone()).chain(cells.iter().cloned()).collect());}
    let id=drawing.id();
    drawing.name_at(format!("{id}[1,1]"),"table[1,1] (corner_label)".into(),"/data/corner_label".into());
    for index in 0..columns.len() {
        let column=index+2;
        drawing.name_at(format!("{id}[1,{column}]"),format!("table[1,{column}] (columns[{index}])"),format!("/data/columns/{index}"));
    }
    for (row_index,row_cells) in cells.iter().enumerate() {
        let row=row_index+2;
        drawing.name_at(format!("{id}[{row},1]"),format!("table[{row},1] (rows[{row_index}])"),format!("/data/rows/{row_index}"));
        for col_index in 0..row_cells.len() {
            let column=col_index+2;
            drawing.name_at(format!("{id}[{row},{column}]"),format!("table[{row},{column}] (cells[{row_index}][{col_index}])"),format!("/data/cells/{row_index}/{col_index}"));
        }
    }
    Ok((id,table))
}

/// The terms of a formula below each other, and what they make.
fn formula(drawing: &mut Drawing, items: &[PartItem], center: &str) -> Result<()> {
    count(items.len(),2,4)?;
    if items.iter().any(|item|item.value.is_some()) && items.iter().any(|item|item.value.is_none()) {return Err(Error::Invalid("formula values must be supplied for every term or none".into()));}
    for (index,item) in items.iter().enumerate() {let top=100.0+index as f64*76.0;
        drawing.text_on("+",[164.0,top,36.0,40.0],28.0,"@accent1","@lt1",true,TextAlign::Center);drawing.text(&item.label,[220.0,top,300.0,46.0],22.0,"@dk1",true,TextAlign::Left);drawing.text(&item.detail,[540.0,top,480.0,54.0],17.0,"@dk2",false,TextAlign::Left);
        if let Some(value)=item.value {drawing.text_on(&display(value),[236.0,top+36.0,768.0,40.0],24.0,&accent(index),"@lt1",true,TextAlign::Left);}
    }
    let result=if items[0].value.is_some() {let value:f64=items.iter().map(|item|item.value.unwrap_or(0.0)).sum();super::finite(value)?;format!("{} = {}",center,display(value))} else {center.into()};
    drawing.text_on(&result,[120.0,436.0,912.0,64.0],28.0,"@accent1","@lt1",true,TextAlign::Center); Ok(())
}

fn quantities(drawing: &mut Drawing, items: &[PartItem], category: &str, variant: usize) -> Result<()> {
    count(items.len(),if category=="grow" {3} else {2},if category=="grow" || (category=="ranking" && variant==1) {3} else {6})?;
    if items.iter().any(|item|item.value.is_none_or(|value|value<0.0)) {return Err(Error::Invalid("scale diagrams require nonnegative values".into()));}
    let mut items=items.to_vec(); if category=="ranking" {items.sort_by(|left,right|right.value.unwrap_or(0.0).total_cmp(&left.value.unwrap_or(0.0)));}
    let maximum=items.iter().filter_map(|item|item.value).fold(0.0,f64::max); if maximum<=0.0 {return Err(Error::Invalid("scale diagrams require a positive maximum".into()));}
    if category=="grow" {if items.windows(2).any(|pair|pair[0].value<pair[1].value) {return Err(Error::Invalid("TAM >= SAM >= SOM is required".into()));} return market(drawing,&items,variant,maximum);}
    let slot=1080.0/items.len() as f64;
    for (index,item) in items.iter().enumerate() {let value=item.value.unwrap_or(0.0);let ratio=value/maximum;let shade=accent(index);let left=36.0+index as f64*slot;
        if (category=="scale-contrast" && variant==1) || (category=="ranking" && variant!=1) {let top=100.0+index as f64*376.0/items.len() as f64;
            let rank=items.iter().position(|candidate|candidate.value==item.value).unwrap_or(index)+1;let label=if category=="ranking" {format!("{rank:02}  {}",item.label)} else {item.label.clone()}; drawing.text(&label,[28.0,top,240.0,46.0],19.0,"@dk1",true,TextAlign::Left);
            if variant!=2 {drawing.rect([288.0,top+8.0,700.0*ratio,28.0],&shade);}else{drawing.rect([288.0,top+48.0,700.0,1.0],"@lt2");drawing.text(&item.detail,[288.0,top,660.0,44.0],17.0,"@dk2",false,TextAlign::Left);}
            drawing.text_on(&display(value),[1004.0,top,116.0,44.0],24.0,&shade,"@lt1",true,TextAlign::Right);
        } else {
            let size=(slot-44.0).min(256.0)*ratio.sqrt();let top=414.0-size;
            if category=="ranking" {let height=250.0*ratio;let rank=items.iter().position(|candidate|candidate.value==item.value).unwrap_or(index)+1;drawing.rect([left+24.0,414.0-height,slot-48.0,height],"@lt2");drawing.text_on(&format!("#{rank:02}"),[left,382.0-height,slot,30.0],22.0,&shade,"@lt1",true,TextAlign::Center);}
            else if size>0.0 {drawing.shape(if variant==2 {"rect"} else {"ellipse"},[left+(slot-size)/2.0,top,size,size],"@lt2",&shade);}
            drawing.text_on(&display(value),[left,420.0,slot,36.0],24.0,&shade,"@lt1",true,TextAlign::Center);drawing.text(&item.label,[left+8.0,458.0,slot-16.0,42.0],18.0,"@dk1",true,TextAlign::Center);
        }
    }
    Ok(())
}

fn market(drawing: &mut Drawing, items: &[PartItem], variant: usize, maximum: f64) -> Result<()> {
    for (index,item) in items.iter().enumerate() {let value=item.value.unwrap_or(0.0);let shade=accent(index);
        if variant==2 {let top=112.0+index as f64*120.0;drawing.text_on(&item.label,[24.0,top,164.0,42.0],22.0,&shade,"@lt1",true,TextAlign::Left);drawing.rect([220.0,top+8.0,716.0*value/maximum,30.0],&shade);drawing.text(&display(value),[960.0,top,160.0,42.0],28.0,"@dk1",true,TextAlign::Right);drawing.text(&item.detail,[220.0,top+54.0,716.0,36.0],17.0,"@dk2",false,TextAlign::Left);}
        else {let size=360.0*(value/maximum).sqrt();if size>0.0 {drawing.shape(if variant==0 {"ellipse"} else {"rect"},[360.0-size/2.0,472.0-size,size,size],"@lt1",&shade);}let top=116.0+index as f64*120.0;drawing.text_on(&format!("{}  {}",item.label,display(value)),[764.0,top,340.0,50.0],26.0,&shade,"@lt1",true,TextAlign::Left);drawing.text(&item.detail,[764.0,top+54.0,340.0,48.0],18.0,"@dk2",false,TextAlign::Left);}
    }
    Ok(())
}

/// Bars over periods with a mark at the end of each. `centered` draws the other variants.
fn timeline(drawing: &mut Drawing, data: &PartData) -> Result<()> {
    let PartData::Timeline { periods,tasks }=data else {return Err(Error::Invalid("timeline data required".into()));};let column=832.0/periods.len() as f64;let row=328.0/tasks.len() as f64;
    for (index,period) in periods.iter().enumerate() {let left=288.0+index as f64*column;drawing.text(period,[left,98.0,column,36.0],16.0,"@dk2",false,TextAlign::Center);drawing.rect([left,146.0,1.0,328.0],"@lt2");}
    for (index,task) in tasks.iter().enumerate() {let top=148.0+index as f64*row;let left=288.0+task.start as f64*column;let width=(task.end-task.start) as f64*column;let shade=accent(index);drawing.text(&task.label,[24.0,top+8.0,238.0,row-8.0],18.0,"@dk1",true,TextAlign::Left);drawing.rect([left,top+10.0,width,row-20.0],&shade);
        drawing.shape("diamond",[left+width-12.0,top+row/2.0-12.0,24.0,24.0],"@lt1",&shade);
    } Ok(())
}

fn map(drawing: &mut Drawing, variant: usize, data: &PartData) -> Result<()> {
    let PartData::Map { points }=data else {return Err(Error::Invalid("map data required".into()));};
    let land:serde_json::Value=serde_json::from_str(include_str!("world-land.geojson"))?;
    let width=if variant==2 {736.0} else {768.0};let left=if variant==2 {24.0} else {160.0};let top=96.0;
    let project=|longitude:f64,latitude:f64| [left+(longitude+180.0)/360.0*width,top+(90.0-latitude)/180.0*(width/2.0)];
    let features=land["features"].as_array().ok_or_else(||Error::Invalid("bundled land features".into()))?;
    for feature in features {let geometry=&feature["geometry"];let coordinates=geometry["coordinates"].as_array().ok_or_else(||Error::Invalid("bundled land coordinates".into()))?;
        let polygons:Vec<_>=if geometry["type"]=="Polygon" {vec![&geometry["coordinates"]]} else {coordinates.iter().collect()};
        for polygon in polygons {let ring=polygon[0].as_array().ok_or_else(||Error::Invalid("bundled land polygon".into()))?;let ring=ring.iter().map(|point| {let longitude=point[0].as_f64().ok_or_else(||Error::Invalid("bundled longitude".into()))?;let latitude=point[1].as_f64().ok_or_else(||Error::Invalid("bundled latitude".into()))?;Ok(project(longitude,latitude))}).collect::<Result<Vec<_>>>()?;drawing.polygon(ring,"@lt2","@lt2");}
    }
    let maximum=points.iter().filter_map(|point|point.value).fold(0.0,f64::max).max(1.0);
    for (index,point) in points.iter().enumerate() {let position=project(point.longitude,point.latitude);let size=if variant==1 {48.0*(point.value.ok_or_else(||Error::Invalid("proportional markers require values".into()))?/maximum).sqrt()} else {12.0};if size>0.0 {drawing.shape("ellipse",[position[0]-size/2.0,position[1]-size/2.0,size,size],"@lt1",&accent(index));}
        if variant==2 {let row=96.0+index as f64*46.0;drawing.text_on(&format!("{}  {}",index+1,point.label),[824.0,row,296.0,40.0],18.0,&accent(index),"@lt1",true,TextAlign::Left);drawing.text(&(index+1).to_string(),[position[0]-12.0,position[1]-12.0,24.0,26.0],14.0,"@dk1",true,TextAlign::Center);}
        else {let below=position[1]+size/2.0+8.0;let top=if below+34.0>512.0 {position[1]-size/2.0-8.0-34.0} else {below};drawing.text_on(&point.label,[(position[0]-60.0).clamp(24.0,992.0),top,136.0,34.0],16.0,&accent(index),"@lt2",true,TextAlign::Center);}
    }
    drawing.text("Natural Earth 1:110m / equirectangular / land outlines",[24.0,484.0,1096.0,24.0],12.0,"@dk2",false,TextAlign::Left);Ok(())
}