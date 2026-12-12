import org.eclipse.jgit.lib.*; import org.eclipse.jgit.revwalk.*; import org.eclipse.jgit.treewalk.*; import org.eclipse.jgit.internal.storage.file.FileRepository; import java.io.File; import java.util.*;
public class Check { public static void main(String[] a) throws Exception {
 Repository r=new FileRepository(new File(a[0])); ObjectId head=r.resolve("HEAD");
 long t0=System.nanoTime(); List<ObjectId> ids=new ArrayList<>();
 try(RevWalk rw=new RevWalk(r); TreeWalk tw=new TreeWalk(r)){ tw.addTree(rw.parseCommit(head).getTree()); tw.setRecursive(true); while(tw.next()) ids.add(tw.getObjectId(0)); }
 long t1=System.nanoTime(); ObjectId empty=new ObjectInserter.Formatter().idFor(Constants.OBJ_BLOB,new byte[0]);
 int n=0; for(ObjectId id: ids){ if(!empty.equals(id) && r.getObjectDatabase().has(id)) n++; }
 long t2=System.nanoTime();
 System.out.printf("%s: %d files, tree walk %d ms, has() check %d ms (%.3f ms/file), valid %d%n",a[0].replaceAll(".*/",""),ids.size(),(t1-t0)/1000000,(t2-t1)/1000000,(t2-t1)/1e6/ids.size(),n);
 if(a.length>1){ int m=Integer.parseInt(a[1]); long t3=System.nanoTime(); int k=0; for(ObjectId id: ids){ if(k++>=m)break; try(ObjectReader or=r.newObjectReader()){ or.open(id).getSize(); } } System.out.printf("old check (open+getSize) on first %d: %.2f ms/file%n",m,(System.nanoTime()-t3)/1e6/m);}
}}
