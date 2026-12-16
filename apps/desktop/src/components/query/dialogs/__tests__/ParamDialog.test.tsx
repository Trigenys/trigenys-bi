// @vitest-environment jsdom
import {render,screen,fireEvent} from '@testing-library/react';
import {describe,it,expect,vi} from 'vitest';
import {ParamDialog} from '../ParamDialog';

describe('ParamDialog numeric range validation',()=>{
  it('rejects negative, fractional, missing and unsafe integer values before sending a step',()=>{
    const apply=vi.fn();
    render(<ParamDialog title="Range" fields={[{key:'offset',label:'Offset',type:'integer',defaultValue:0,min:0}]} onClose={()=>{}} onApply={apply}/>);
    const field=screen.getByTestId('param-field-offset');
    const ok=screen.getByRole('button',{name:'OK'}) as HTMLButtonElement;
    for(const value of ['-1','1.5','','9007199254740992']){
      fireEvent.change(field,{target:{value}});
      expect(ok.disabled).toBe(true);
      fireEvent.click(ok);
    }
    expect(apply).not.toHaveBeenCalled();
    fireEvent.change(field,{target:{value:'3'}});
    expect(ok.disabled).toBe(false);
    fireEvent.click(ok);
    expect(apply).toHaveBeenCalledWith({offset:3});
  });
});
