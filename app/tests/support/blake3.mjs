// BLAKE3 (hash mode, 32-byte output) for the isolated UI tests. Node's crypto
// has no BLAKE3, and the tests add no package. Follows the reference
// implementation (github.com/BLAKE3-team/BLAKE3, reference_impl.rs) on a
// whole input; checked against the Rust `blake3` crate the product uses.
const IV=Uint32Array.of(0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19);
const PERMUTATION=[2,6,3,10,7,0,4,13,1,11,12,5,9,14,15,8];
const CHUNK_START=1,CHUNK_END=2,PARENT=4,ROOT=8,CHUNK_LEN=1024,BLOCK_LEN=64;
const rotr=(x,n)=>(x>>>n)|(x<<(32-n));
function g(s,a,b,c,d,x,y){
 s[a]=s[a]+s[b]+x;s[d]=rotr(s[d]^s[a],16);s[c]=s[c]+s[d];s[b]=rotr(s[b]^s[c],12);
 s[a]=s[a]+s[b]+y;s[d]=rotr(s[d]^s[a],8);s[c]=s[c]+s[d];s[b]=rotr(s[b]^s[c],7);
}
function compress(cv,block,counter,length,flags){
 const s=new Uint32Array(16);s.set(cv);s.set(IV.subarray(0,4),8);
 s[12]=counter%2**32;s[13]=Math.floor(counter/2**32);s[14]=length;s[15]=flags;
 let m=block;
 for(let round=0;round<7;round++){
  g(s,0,4,8,12,m[0],m[1]);g(s,1,5,9,13,m[2],m[3]);g(s,2,6,10,14,m[4],m[5]);g(s,3,7,11,15,m[6],m[7]);
  g(s,0,5,10,15,m[8],m[9]);g(s,1,6,11,12,m[10],m[11]);g(s,2,7,8,13,m[12],m[13]);g(s,3,4,9,14,m[14],m[15]);
  m=Uint32Array.from(PERMUTATION,i=>m[i]);
 }
 for(let i=0;i<8;i++){s[i]^=s[i+8];s[i+8]^=cv[i];}
 return s;
}
function words(bytes,start,length){
 const block=new Uint32Array(16);
 for(let i=0;i<length;i++)block[i>>2]|=bytes[start+i]<<(8*(i&3));
 return block;
}
// The last block of a chunk, not yet compressed: the caller adds ROOT or not.
function chunkOutput(bytes,start,end,counter){
 let cv=IV.slice();const blocks=Math.max(1,Math.ceil((end-start)/BLOCK_LEN));
 for(let b=0;;b++){
  const at=start+b*BLOCK_LEN,length=Math.min(BLOCK_LEN,end-at);
  const flags=(b===0?CHUNK_START:0)|(b===blocks-1?CHUNK_END:0),block=words(bytes,at,length);
  if(b===blocks-1)return {cv,block,counter,length,flags};
  cv=compress(cv,block,counter,length,flags).slice(0,8);
 }
}
const chainingValue=o=>compress(o.cv,o.block,o.counter,o.length,o.flags).slice(0,8);
function parentOutput(left,right){const block=new Uint32Array(16);block.set(left);block.set(right,8);return {cv:IV.slice(),block,counter:0,length:BLOCK_LEN,flags:PARENT};}

/** BLAKE3 of a string (UTF-8) or bytes, as 64 lowercase hex characters. */
export function blake3Hex(input){
 const bytes=typeof input==='string'?Buffer.from(input,'utf8'):input;
 const chunks=Math.max(1,Math.ceil(bytes.length/CHUNK_LEN)),stack=[];
 for(let c=0;c<chunks-1;c++){
  let cv=chainingValue(chunkOutput(bytes,c*CHUNK_LEN,(c+1)*CHUNK_LEN,c));
  for(let total=c+1;(total&1)===0;total>>=1)cv=chainingValue(parentOutput(stack.pop(),cv));
  stack.push(cv);
 }
 let output=chunkOutput(bytes,(chunks-1)*CHUNK_LEN,bytes.length,chunks-1);
 while(stack.length)output=parentOutput(stack.pop(),chainingValue(output));
 const root=compress(output.cv,output.block,output.counter,output.length,output.flags|ROOT);
 return Buffer.from(root.slice(0,8).buffer).toString('hex');
}
