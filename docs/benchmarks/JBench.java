import java.io.*;import java.nio.file.*;import java.util.*;
import org.eclipse.jgit.lib.*;import org.eclipse.jgit.storage.file.FileRepositoryBuilder;
import org.eclipse.jgit.treewalk.TreeWalk;import org.eclipse.jgit.revwalk.*;
public class JBench{
 public static void main(String[] a)throws Exception{
  File dir=new File(a[0]);
  long t0=System.nanoTime();
  try(Repository repo=new FileRepositoryBuilder().setGitDir(dir).setMustExist(true).build()){
   ObjectId head=repo.resolve("HEAD");
   long t1=System.nanoTime();
   List<ObjectId> blobs=new ArrayList<>();List<Long> sizes=new ArrayList<>();
   try(RevWalk rw=new RevWalk(repo);TreeWalk tw=new TreeWalk(repo);ObjectReader r=repo.newObjectReader()){
     tw.addTree(rw.parseCommit(head).getTree());tw.setRecursive(true);
     long t2=System.nanoTime();int n=0;
     while(tw.next()){blobs.add(tw.getObjectId(0));n++;}
     long t3=System.nanoTime();
     for(ObjectId id:blobs)sizes.add(r.getObjectSize(id,Constants.OBJ_BLOB));
     long t4=System.nanoTime();
     System.out.printf("open+resolve %.0f ms | tree walk %d files %.0f ms | size lookup per file %.0f ms total (%.3f ms/file)%n",(t1-t0)/1e6,n,(t3-t2)/1e6,(t4-t3)/1e6,(t4-t3)/1e6/n);
     // open stream first-byte latency + throughput on random blobs
     Random rnd=new Random(7);int N=Integer.parseInt(a[1]);long bytes=0;double ttfb=0;long ts=System.nanoTime();
     for(int i=0;i<N;i++){int k=rnd.nextInt(blobs.size());ObjectLoader l=r.open(blobs.get(k));long s0=System.nanoTime();
       try(InputStream in=l.isLarge()?l.openStream():new ByteArrayInputStream(l.getCachedBytes(Integer.MAX_VALUE))){
         byte[] buf=new byte[1<<20];int x=in.read(buf);ttfb+=(System.nanoTime()-s0)/1e6;bytes+=Math.max(x,0);int y;while((y=in.read(buf))>0)bytes+=y;}}
     double secs=(System.nanoTime()-ts)/1e9;
     System.out.printf("random read %d blobs: %.1f MB in %.1f s = %.1f MB/s | avg time-to-first-byte %.0f ms%n",N,bytes/1e6,secs,bytes/1e6/secs,ttfb/N);
   }
  }}}
