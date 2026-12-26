use std::fmt::Write as _;

pub fn emit_envelope_step(bbox_mm: [f64; 3]) -> String {
    let lx = bbox_mm[0].max(1.0);
    let ly = bbox_mm[1].max(1.0);
    let lz = bbox_mm[2].max(1.0);

    let mut s = String::with_capacity(4096);
    let _ = writeln!(s, "ISO-10303-21;");
    let _ = writeln!(s, "HEADER;");
    let _ = writeln!(s, "FILE_DESCRIPTION(('Keep-in envelope'),'2;1');");
    let _ = writeln!(s, "FILE_NAME('envelope.step','2026-01-01T00:00:00',('Linesman'),(''),'linesman','linesman','');");
    let _ = writeln!(s, "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));");
    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "DATA;");

    let _ = writeln!(s, "#1=APPLICATION_CONTEXT('automotive design');");
    let _ = writeln!(s, "#2=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#1);");
    let _ = writeln!(s, "#3=PRODUCT_CONTEXT('',#1,'mechanical');");
    let _ = writeln!(s, "#4=PRODUCT('ENVELOPE','Keep-In Envelope','',(#3));");
    let _ = writeln!(s, "#5=PRODUCT_DEFINITION_FORMATION('','',#4);");
    let _ = writeln!(s, "#6=PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');");
    let _ = writeln!(s, "#7=PRODUCT_DEFINITION('design','',#5,#6);");
    let _ = writeln!(s, "#8=PRODUCT_DEFINITION_SHAPE('','',#7);");
    let _ = writeln!(s, "#9=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));");
    let _ = writeln!(s, "#10=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));");
    let _ = writeln!(s, "#11=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());");
    let _ = writeln!(
        s,
        "#12=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-06),#9,'distance_accuracy_value','confusion accuracy');"
    );
    let _ = writeln!(
        s,
        "#13=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#12))GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,#10,#11))REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY'));"
    );

    let pts: [[f64; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [lx, 0.0, 0.0],
        [lx, ly, 0.0],
        [0.0, ly, 0.0],
        [0.0, 0.0, lz],
        [lx, 0.0, lz],
        [lx, ly, lz],
        [0.0, ly, lz],
    ];
    for (k, p) in pts.iter().enumerate() {
        let cp = 20 + k;
        let vp = 30 + k;
        let _ = writeln!(s, "#{cp}=CARTESIAN_POINT('P{k}',({:.3},{:.3},{:.3}));", p[0], p[1], p[2]);
        let _ = writeln!(s, "#{vp}=VERTEX_POINT('V{k}',#{cp});");
    }

    let edges: [(usize, usize); 12] =
        [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
    for (e_idx, &(a, b)) in edges.iter().enumerate() {
        let dx = pts[b][0] - pts[a][0];
        let dy = pts[b][1] - pts[a][1];
        let dz = pts[b][2] - pts[a][2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1.0);
        let dir_id = 40 + e_idx;
        let vec_id = 60 + e_idx;
        let ln_id = 80 + e_idx;
        let ec_id = 100 + e_idx;
        let _ = writeln!(s, "#{dir_id}=DIRECTION('D{e_idx}',({:.6},{:.6},{:.6}));", dx / len, dy / len, dz / len);
        let _ = writeln!(s, "#{vec_id}=VECTOR('VEC{e_idx}',#{dir_id},{:.3});", len);
        let _ = writeln!(s, "#{ln_id}=LINE('L{e_idx}',#{},#{vec_id});", 20 + a);
        let _ = writeln!(s, "#{ec_id}=EDGE_CURVE('E{e_idx}',#{},#{},#{ln_id},.T.);", 30 + a, 30 + b);
    }

    struct FaceDef {
        origin: [f64; 3],
        normal: [f64; 3],
        ref_dir: [f64; 3],
        oriented_edges: [(usize, bool); 4],
    }
    let faces = [
        FaceDef {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
            ref_dir: [1.0, 0.0, 0.0],
            oriented_edges: [(0, false), (3, false), (2, false), (1, false)],
        },
        FaceDef {
            origin: [0.0, 0.0, lz],
            normal: [0.0, 0.0, 1.0],
            ref_dir: [1.0, 0.0, 0.0],
            oriented_edges: [(4, true), (5, true), (6, true), (7, true)],
        },
        FaceDef {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
            ref_dir: [1.0, 0.0, 0.0],
            oriented_edges: [(0, true), (9, true), (4, false), (8, false)],
        },
        FaceDef {
            origin: [lx, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
            ref_dir: [0.0, 1.0, 0.0],
            oriented_edges: [(1, true), (10, true), (5, false), (9, false)],
        },
        FaceDef {
            origin: [0.0, ly, 0.0],
            normal: [0.0, 1.0, 0.0],
            ref_dir: [-1.0, 0.0, 0.0],
            oriented_edges: [(2, true), (11, true), (6, false), (10, false)],
        },
        FaceDef {
            origin: [0.0, 0.0, 0.0],
            normal: [-1.0, 0.0, 0.0],
            ref_dir: [0.0, -1.0, 0.0],
            oriented_edges: [(3, true), (8, true), (7, false), (11, false)],
        },
    ];

    let mut next_id = 120u32;
    let mut face_ids = Vec::with_capacity(6);
    for (f_idx, fd) in faces.iter().enumerate() {
        let mut oe_ids = Vec::with_capacity(4);
        for &(e_idx, same) in &fd.oriented_edges {
            let id = next_id;
            next_id += 1;
            let sense = if same { ".T." } else { ".F." };
            let _ = writeln!(s, "#{id}=ORIENTED_EDGE('',*,*,#{}, {sense});", 100 + e_idx);
            oe_ids.push(id);
        }
        let el_id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{el_id}=EDGE_LOOP('',(#{},#{},#{},#{}));", oe_ids[0], oe_ids[1], oe_ids[2], oe_ids[3]);
        let fob_id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{fob_id}=FACE_OUTER_BOUND('',#{el_id},.T.);");

        let pt_id = next_id;
        next_id += 1;
        let _ = writeln!(
            s,
            "#{pt_id}=CARTESIAN_POINT('FO{f_idx}',({:.3},{:.3},{:.3}));",
            fd.origin[0], fd.origin[1], fd.origin[2]
        );
        let n_id = next_id;
        next_id += 1;
        let _ = writeln!(
            s,
            "#{n_id}=DIRECTION('FN{f_idx}',({:.3},{:.3},{:.3}));",
            fd.normal[0], fd.normal[1], fd.normal[2]
        );
        let r_id = next_id;
        next_id += 1;
        let _ = writeln!(
            s,
            "#{r_id}=DIRECTION('FR{f_idx}',({:.3},{:.3},{:.3}));",
            fd.ref_dir[0], fd.ref_dir[1], fd.ref_dir[2]
        );
        let ax_id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{ax_id}=AXIS2_PLACEMENT_3D('FA{f_idx}',#{pt_id},#{n_id},#{r_id});");
        let pl_id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{pl_id}=PLANE('PL{f_idx}',#{ax_id});");
        let af_id = next_id;
        next_id += 1;
        let _ = writeln!(s, "#{af_id}=ADVANCED_FACE('F{f_idx}',(#{fob_id}),#{pl_id},.T.);");
        face_ids.push(af_id);
    }

    let cs_id = next_id;
    next_id += 1;
    let _ = writeln!(
        s,
        "#{cs_id}=CLOSED_SHELL('ENVELOPE_SHELL',(#{},#{},#{},#{},#{},#{}));",
        face_ids[0], face_ids[1], face_ids[2], face_ids[3], face_ids[4], face_ids[5]
    );
    let brep_id = next_id;
    next_id += 1;
    let _ = writeln!(s, "#{brep_id}=MANIFOLD_SOLID_BREP('KEEP_IN_ENVELOPE',#{cs_id});");
    let sdr_id = next_id;
    next_id += 1;
    let _ = writeln!(s, "#{sdr_id}=ADVANCED_BREP_SHAPE_REPRESENTATION('ENVELOPE_REP',(#{brep_id}),#13);");
    let _ = writeln!(s, "#{next_id}=SHAPE_DEFINITION_REPRESENTATION(#8,#{sdr_id});");

    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "END-ISO-10303-21;");
    s
}
