'use strict';
// Compatibility subset used by the pinned storage driver. One connection per database.
const {DatabaseSync}=require('node:sqlite');
const names={1:'ERROR',5:'BUSY',6:'LOCKED',8:'READONLY',10:'IOERR',11:'CORRUPT',13:'FULL',14:'CANTOPEN',19:'CONSTRAINT',26:'NOTADB',1555:'CONSTRAINT_PRIMARYKEY',2067:'CONSTRAINT_UNIQUE',787:'CONSTRAINT_FOREIGNKEY',1299:'CONSTRAINT_NOTNULL',261:'BUSY_RECOVERY',517:'BUSY_SNAPSHOT'};
// The backend checks better-sqlite3 error codes.
const guard=(fn,self,args)=>{try{return fn.apply(self,args);}catch(e){if(e?.errcode)e.code='SQLITE_'+(names[e.errcode]||names[e.errcode&255]||'ERROR');throw e;}};
module.exports=class Database extends DatabaseSync{
 constructor(file=':memory:',o={}){
  if(o.fileMustExist&&!require('node:fs').existsSync(file))throw Object.assign(Error('unable to open database file'),{code:'SQLITE_CANTOPEN'});
  guard(()=>super(file,{readOnly:!!o.readonly,timeout:o.timeout??5000}));
  this.name=file;this.readonly=!!o.readonly;
  // Leave no pending write-ahead log for backups. better-sqlite3 also closes at exit.
  if(!this.readonly&&file!==':memory:')process.once('exit',()=>{try{super.exec('PRAGMA busy_timeout=500;PRAGMA wal_checkpoint(TRUNCATE)');this.close();}catch{}});
 }
 get inTransaction(){return this.isTransaction;}
 get open(){return this.isOpen;}
 exec(sql){guard(super.exec,this,[sql]);return this;}
 pragma(sql,opts){
  const rows=super.prepare('PRAGMA '+sql).all();
  return opts?.simple?Object.values(rows[0]||{})[0]:rows;
 }
 prepare(sql){
  const stmt=guard(super.prepare,this,[sql]);
  stmt.setAllowUnknownNamedParameters(true);
  const {run,get,all,iterate}=stmt;let one=false;
  const first=r=>r===undefined?r:Object.values(r)[0];
  stmt.raw=(on=true)=>{stmt.setReturnArrays(on);return stmt;};
  stmt.pluck=(on=true)=>{one=on;return stmt;};
  stmt.run=(...a)=>guard(run,stmt,a);
  stmt.get=(...a)=>{const r=guard(get,stmt,a);return one?first(r):r;};
  stmt.all=(...a)=>{const r=guard(all,stmt,a);return one?r.map(first):r;};
  stmt.iterate=(...a)=>{const r=guard(iterate,stmt,a);return one?r.map(first):r;};
  return stmt;
 }
 transaction(fn){
  const wrap=kind=>(...args)=>{
   const nested=this.isTransaction;
   this.exec(nested?'SAVEPOINT craft_nested':'BEGIN '+kind);
   try{
    const value=fn(...args);
    this.exec(nested?'RELEASE craft_nested':'COMMIT');
    return value;
   }catch(e){
    if(this.isTransaction)this.exec(nested?'ROLLBACK TO craft_nested; RELEASE craft_nested':'ROLLBACK');
    throw e;
   }
  };
  const run=wrap('DEFERRED');
  for(const kind of ['deferred','immediate','exclusive'])run[kind]=wrap(kind.toUpperCase());
  return run;
 }
};
