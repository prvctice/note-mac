import * as T from '../shared-pool/vendor/three.module.js';
import type {PerformanceUniforms} from './performance.js';

/** A scene object the depth pass may hide: meshes with a transparent material, and points. */
type Drawn=T.Object3D&{isMesh?:true;isPoints?:true;material?:T.Material};

// A real light-space depth render provides fish occlusion for both the bodies
// and the participating water. The fins' fine membranes don't cast solid cards.
export function createLightRig(renderer:T.WebGLRenderer,scene:T.Scene,performanceUniforms:Partial<PerformanceUniforms>={}){
  const camera=new T.OrthographicCamera(-8,8,8,-8,.2,28);
  camera.position.set(-2.8,6.8,5.4);camera.lookAt(2.628,-5,-2.388);camera.updateMatrixWorld();
  const target=new T.WebGLRenderTarget(1024,1024,{depthTexture:new T.DepthTexture(1024,1024),minFilter:T.NearestFilter,magFilter:T.NearestFilter});
  const matrix=new T.Matrix4().set(.5,0,0,.5,0,.5,0,.5,0,0,.5,.5,0,0,0,1).multiply(camera.projectionMatrix).multiply(camera.matrixWorldInverse);
  const backCamera=new T.OrthographicCamera(-8,8,8,-8,.2,28);backCamera.position.set(-.6,6.2,-3.4);backCamera.lookAt(.52,-5,-.488);backCamera.updateMatrixWorld();
  const backTarget=new T.WebGLRenderTarget(1024,1024,{depthTexture:new T.DepthTexture(1024,1024),minFilter:T.NearestFilter,magFilter:T.NearestFilter});
  const backMatrix=new T.Matrix4().set(.5,0,0,.5,0,.5,0,.5,0,0,.5,.5,0,0,0,1).multiply(backCamera.projectionMatrix).multiply(backCamera.matrixWorldInverse);
  const depth=new T.MeshDepthMaterial();
  return {
    uniforms:{...performanceUniforms,lightDepth:{value:target.depthTexture},lightMatrix:{value:matrix},backLightDepth:{value:backTarget.depthTexture},backLightMatrix:{value:backMatrix}},
    dispose(){target.dispose();backTarget.dispose();depth.dispose();},
    render(){
      const hidden:T.Object3D[]=[];scene.traverse((o:Drawn)=>{if(o.isMesh && o.material?.transparent || o.isPoints){if(o.visible){o.visible=false;hidden.push(o);}}});
      const original=scene.overrideMaterial;scene.overrideMaterial=depth;
      renderer.setRenderTarget(target);renderer.clear();renderer.render(scene,camera);
      renderer.setRenderTarget(backTarget);renderer.clear();renderer.render(scene,backCamera);
      scene.overrideMaterial=original;for(const o of hidden)o.visible=true;
    }
  };
}
export type LightRig=ReturnType<typeof createLightRig>;
