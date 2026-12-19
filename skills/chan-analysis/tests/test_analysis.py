import io,random,sys,tempfile,unittest
from contextlib import redirect_stdout
from datetime import datetime,timezone
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
import analyze as A

def edges(path):
    return [dict(start=i,event=i+1,p0=a,p1=b,l=min(a,b),h=max(a,b),sign=1 if b>a else -1,known=i+2) for i,(a,b) in enumerate(zip(path,path[1:]))]

class Analysis(unittest.TestCase):
    def test_no_gap(self):
        result,tail=A.next_segment(edges([95,108,100,118,106,115,103]),0)
        self.assertEqual(result,(3,5,'no_gap',5))
        self.assertIsNone(tail)
    def test_gap_wait_and_confirm(self):
        data=[95,108,100,118,111,115,104,109,106,113]
        r,tail=A.next_segment(edges(data[:7]),0)
        self.assertIsNone(r); self.assertEqual(tail['event'],3)
        r,_=A.next_segment(edges(data),0)
        self.assertEqual(r,(3,8,'gap_opposite_fractal',5))
        r,_=A.next_segment(edges([-v for v in data]),0)
        self.assertEqual(r,(3,8,'gap_opposite_fractal',5))
    def test_gap_invalidated(self):
        x=[95,108,100,118,111,115,104,119,106,113]
        r,t=A.next_segment(edges(x),0)
        self.assertIsNone(r); self.assertNotEqual(t.get('event'),3)
    def test_pen_profiles(self):
        a=dict(sign=-1,price=10,event=1,norm=1)
        b=dict(sign=1,price=20,event=5,norm=4)
        p=[a];A.add_pivot(p,b,'old');self.assertEqual(len(p),1)
        A.add_pivot(p,b,'new');self.assertEqual(len(p),2)
    def test_centers_and_third(self):
        xs=edges([100,110,102,112,106,115,111,118])
        out=A.structures(xs,[0]*12)
        self.assertEqual((out['centers'][0]['zd'],out['centers'][0]['zg']),(102,110))
        found=[q for q in out['points'] if q['state']=='confirmed']
        self.assertEqual([(q['type'],q['event']) for q in found],[('B3',6)])
    def test_second_third_can_overlap(self):
        path=[150,170,155,165,140,149,138,148,130,155,149]
        for d,labels in [(1,('B1','B2','B3')),(-1,('S1','S2','S3'))]:
            xs=edges([d*v for v in path])
            for e in xs:
                for k in ('start','known','event'):e[k]+=140
            hist=[0.]*170;hist[144]=-2*d;hist[148]=-d
            ps=A.structures(xs,hist)['points']
            found={q['type']:q['event'] for q in ps if q['state']=='confirmed'}
            self.assertEqual(tuple(found.get(k) for k in labels),(148,150,150))
    def test_gap_and_clock(self):
        tz=A.ZoneInfo('America/New_York'); o=datetime(2026,12,15,14,30,tzinfo=timezone.utc)
        b=[A.Bar(o+i*A.MIN,o+(i+1)*A.MIN,10,11,9,10) for i in range(10) if i!=3]
        agg,drop=A.aggregate(b,5,tz,570);self.assertEqual((len(agg),drop),(1,1))
        self.assertEqual(agg[0].time,o+5*A.MIN)
        self.assertRaises(ValueError,A.dt,'2026-11-01T01:30',tz)
    def test_closed_and_cli_validation(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'bars.csv';head='timestamp,open,high,low,close\n'
            p.write_text(head+'2026-12-15T14:30:00Z,10,11,9,10\n2026-12-15T14:31:00Z,10,11,9,10\n')
            with redirect_stdout(io.StringIO()) as out:A.main([str(p),'--levels','1','--as-of','2026-12-15T14:31:00Z'])
            import json
            self.assertEqual(json.loads(out.getvalue())['bars'],1)
            p.write_text(head+'2026-12-15T14:30:00Z,10,8,9,10\n')
            self.assertRaisesRegex(ValueError,'invalid OHLC',A.read,p,None,'open')
    def test_prefix(self):
        o=datetime(2026,12,15,14,30,tzinfo=timezone.utc);rng=random.Random(17);bars=[]
        for i in range(550):
            t=o+i*A.MIN;x=100+round(6*__import__('math').sin(i/4)+.015*i+rng.random(),3)
            bars.append(A.Bar(t,t+A.MIN,x,x+0.2,x-0.2,x))
        for mode in ('old','new'):
            report=A.study(bars,mode)
            self.assertGreater(len(report['pens']),20)
            self.assertGreater(A.verify_prefix(bars,mode,report),20)
if __name__=='__main__':unittest.main()
