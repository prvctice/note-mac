/* A swallow drawn from the underside. Stations are in half wingspans.
   +X towards the bill, +Y down, +Z near wing. The two sides share
   the same contour but turn independently around the wrist. */
export function swallow(distant = false) {
  const vertices: number[] = [], indices: number[] = [];
  function strip(cols: number, rows: number, point: (row: number, u: number) => void) {
    const start = vertices.length/7;
    for (let j = 0; j < rows; j++) for (let i = 0; i <= cols; i++) {
      point(j,i/cols);
      if (i && j) {
        const k = start+j*(cols+1)+i, b = k-cols-1;
        indices.push(b-1,b,k,k,k-1,b-1);
      }
    }
  }

  // One continuous profile from the base of the tail over the crown
  // to the small triangular beak. No eyes or interior feather detail.
  const body = [
    [-.428,-.012,.016,.039],[-.28,-.003,.046,.057],[-.19,.008,.06,.075],
    [-.07,.013,.081,.09],[.043,.017,.09,.096],[.122,.012,.083,.084],
    [.177,-.002,.072,.068],[.224,-.016,.061,.061],[.26,-.021,.059,.058],
    [.289,-.024,.051,.048],[.315,-.02,.031,.031],[.322,-.016,.018,.022],
    [.396,-.018,0,0],
  ];
  strip(distant ? 5 : 14,body.length,(j,u)=>{
    const [x,y,r,w] = body[j], a = 2*Math.PI*u;
    vertices.push(x,y+r*Math.sin(a),w*Math.cos(a),u,j/body.length,0,0);
  });

  // A bowed leading edge comes to a point behind the shoulder.
  // A few long cuts break the trailing edge, like cuts in a brush nib.
  const wing = [
    [0,-.174,.144],[.083,-.222,.162],[.148,-.248,.166],[.24,-.263,.18],
    [.332,-.252,.192],[.395,-.232,.202],[.47,-.209,.204],[.532,-.196,.19],
    [.60,-.205,.151],[.675,-.229,.094],[.753,-.26,.02],
    [.84,-.301,-.087],[.93,-.35,-.208],[1.001,-.399,-.313],[1.089,-.477,-.477],
  ];
  const tail = [
    [-.233,.0,.043],[-.373,.0,.079],[-.449,.0,.101],[-.502,.049,.113],
    [-.60,.105,.133],[-.72,.152,.164],[-.839,.209,.209],
  ];
  for (const side of [-1,1]) {
    strip(distant ? 1 : 4,wing.length,(j,u)=>{
      const [z,back,front] = wing[j];
      const bow = -.035*Math.sin(Math.PI*u)*Math.sin(Math.PI*z);
      vertices.push(back+(front-back)*u,bow,z*side,u,z,1,side);
    });
    if (!distant) {
      // A pair of tapered points left behind the main blade.
      for (const [x,z,dx,dz] of [[-.18,.56,-.278,.33],[-.145,.59,-.306,.421],[-.184,.477,-.172,.252]]) {
        strip(1,5,(j,u)=>{
          const t=j/4;
          vertices.push(x+t*dx+(1-t)*(.125*u-.049)+.025*Math.sin(t*Math.PI),
            .009*t,side*(z+t*dz),u,z+t*dz,1,side);
        });
      }
    }
    strip(2,tail.length,(j,u)=>{
      const [x,a,b]=tail[j], t=j/(tail.length-1);
      vertices.push(x,-.018-.026*t*t,side*(a+(b-a)*u),u,t,2,side);
    });
  }
  return {vertices:new Float32Array(vertices),indices:new Uint16Array(indices)};
}
